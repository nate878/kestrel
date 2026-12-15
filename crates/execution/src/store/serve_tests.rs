//! P1, P4: proof inputs are read at the published tip, owned by the job, and unaffected by later
//! commits and pruning. Each set is verified here as the wallet would, with Commonware's
//! verifiers.

use super::{serve::*, tests::*, *};
use crate::{
    history,
    receipts::{self, Receipt},
    state::{Encoding, Key, Record, Value, record_key, scheme1},
};
use commonware_cryptography::Sha256;
use commonware_runtime::Supervisor as _;
use commonware_storage::merkle::Location;

fn hdr(bytes: &[u8]) -> Header {
    Header::decode(bytes).unwrap()
}

/// Every receipt of the block proves against its `receipts_root`, and the block against the
/// anchor: as the anchor itself (kind 0), or through the history MMR at the anchor's size
/// (kind 1).
pub(super) fn receipts_verify(inputs: &ReceiptInputs, height: u64) -> bool {
    let anchor = hdr(&inputs.anchor);
    let block = hdr(&inputs.block.header);
    let rs: &[Receipt] = &inputs.block.receipts;
    let branches = rs.iter().enumerate().all(|(i, r)| {
        receipts::proof(rs, i as u32)
            .unwrap()
            .verify_element_inclusion::<Sha256>(i as u32, &receipts::leaf(r), &block.receipts_root)
            .is_ok()
    });
    let anchored = match &inputs.history {
        None => block.digest == anchor.digest,
        Some(p) => {
            *p.leaves == anchor.height
                && p.verify_element_inclusion(
                    &history::hasher(),
                    Location::new(height),
                    &block.digest,
                    &anchor.history_root,
                )
        }
    };
    block.height == height && receipts::root(rs) == block.receipts_root && branches && anchored
}

/// The value the inputs prove for `account` (None for absent), if they verify against the
/// anchor's `state_root`.
pub(super) fn state_verifies(inputs: &StateInputs, account: &Key) -> Option<Option<Value>> {
    if scheme1(&inputs.qmdb_root) != hdr(&inputs.anchor).state_root {
        return None;
    }
    let key = record_key(Record::Balance, account);
    match &inputs.evidence {
        StateEvidence::Present(p, v) => p
            .verify::<Sha256, Encoding>(key, v.clone(), &inputs.qmdb_root)
            .then(|| Some(v.clone())),
        StateEvidence::Absent(p) => p.verify::<Sha256>(&key, &inputs.qmdb_root).then_some(None),
    }
}

pub(super) async fn receipt(store: &TestStore, height: u64) -> ReceiptInputs {
    store.receipt_inputs(height).await.unwrap().unwrap()
}

pub(super) async fn committed(ctx: &Ctx, blocks: &[Block], to: usize) -> TestStore {
    let store = TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap();
    extend(store, &blocks[1..=to]).await
}

#[test]
fn receipt_inputs_at_published_tip() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(7)).await;
        let store = committed(&ctx, &blocks, 6).await;
        let tip = receipt(&store, 6).await;
        assert!(tip.history.is_none(), "kind 0 at the tip");
        assert_eq!(tip.anchor, blocks[6].header);
        assert_eq!(tip.block.header, blocks[6].header);
        assert!(receipts_verify(&tip, 6));
        for h in 0..6 {
            let old = receipt(&store, h).await;
            assert_eq!(old.anchor, blocks[6].header);
            assert_eq!(old.block.receipts, blocks[h as usize].receipts);
            assert!(old.history.is_some(), "kind 1 below the tip");
            assert!(receipts_verify(&old, h), "block {h}");
            assert!(
                !receipts_verify(&old, h + 1),
                "block {h} at the wrong height"
            );
        }
        // Above the tip, including a certified block not yet committed.
        let store = certify(store, &blocks[7]).await;
        assert_eq!(store.receipt_inputs(7).await.unwrap().err(), Some(Expired));
        assert_eq!(
            store.receipt_inputs(100).await.unwrap().err(),
            Some(Expired)
        );
    });
}

/// The anchor during a commit: inputs taken while the next block is certified but not delivered
/// are at the published tip, and still verify after that block commits; inputs taken after are
/// at the new tip.
#[test]
fn inputs_at_published_tip_across_commit() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store = committed(&ctx, &blocks, 4).await;
        let store = certify(store, &blocks[5]).await;
        let (present, absent) = (account(1), account(9_999));
        let before = (
            receipt(&store, 2).await,
            receipt(&store, 4).await,
            store.state_inputs(&present).await.unwrap(),
            store.state_inputs(&absent).await.unwrap(),
        );
        assert_eq!(before.0.anchor, blocks[4].header);
        assert_eq!(before.2.anchor, blocks[4].header);
        let value = store.state().get(&key(1)).await.unwrap();
        assert!(value.is_some());

        let store = deliver(store, &blocks[5]).await;
        assert!(receipts_verify(&before.0, 2));
        assert!(receipts_verify(&before.1, 4));
        assert_eq!(state_verifies(&before.2, &present), Some(value));
        assert_eq!(state_verifies(&before.3, &absent), Some(None));

        let after = receipt(&store, 4).await;
        assert_eq!(after.anchor, blocks[5].header);
        assert!(after.history.is_some(), "the old tip is now kind 1");
        assert!(receipts_verify(&after, 4));
        let state = store.state_inputs(&present).await.unwrap();
        assert_eq!(state.anchor, blocks[5].header);
        let now = store.state().get(&key(1)).await.unwrap();
        assert_eq!(state_verifies(&state, &present), Some(now));
        assert!(state_verifies(&before.2, &absent).is_none());
    });
}

/// Inputs taken for a kind-1 and a kind-0 job survive pruning and later commits; a request after
/// the prune is `expired`, both for a block the archive dropped and for one it still holds whose
/// MMR leaf is pruned.
#[test]
fn prune_during_proof_job() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(14)).await;
        let store = committed(&ctx, &blocks, 12).await;
        let kind1 = receipt(&store, 2).await;
        let kind0 = receipt(&store, 12).await;
        let (present, absent) = (account(1), account(9_999));
        let value = store.state().get(&key(1)).await.unwrap();
        let state = (
            store.state_inputs(&present).await.unwrap(),
            store.state_inputs(&absent).await.unwrap(),
        );
        // Sections of four in tests: b past the tip 12 keeps G5's window from 8, and prunes
        // both stores below 8, once.
        let store = store
            .prune_retained(100, Kept::for_tests(4))
            .await
            .unwrap()
            .0;
        assert_eq!(store.history.oldest(), 8);
        let store = extend(store, &blocks[13..15]).await;
        assert!(receipts_verify(&kind1, 2));
        assert!(receipts_verify(&kind0, 12));
        assert_eq!(state_verifies(&state.0, &present), Some(value));
        assert_eq!(state_verifies(&state.1, &absent), Some(None));
        assert_eq!(store.receipt_inputs(2).await.unwrap().err(), Some(Expired));
        assert_eq!(store.receipt_inputs(7).await.unwrap().err(), Some(Expired));
        assert!(receipts_verify(&receipt(&store, 8).await, 8));
        assert!(receipts_verify(&receipt(&store, 9).await, 9));
        drop(store);
        // Pruned history reopens, and still proves what it kept.
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        assert!(receipts_verify(&receipt(&store, 8).await, 8));
        assert_eq!(store.receipt_inputs(7).await.unwrap().err(), Some(Expired));
    });
}

/// A block from the floor through the tip that the archive does not hold is corruption, at the
/// floor and at the tip (the anchor of every receipt request, and of state requests), for proofs
/// and for backfill replies (Y6.4).
#[test]
fn missing_retained_block_is_corrupt() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(12)).await;
        let store = committed(&ctx, &blocks, 12).await;
        let mut store = store
            .prune_retained(12, Kept::for_tests(4))
            .await
            .unwrap()
            .0;
        assert_eq!(store.archive.floor(), Some(8));
        store.hooks.hide_retained = Some(8);
        assert!(matches!(
            store.receipt_inputs(8).await,
            Err(Error::Corrupt(_))
        ));
        // A backfill reply too (Y6.4), at the durable floor itself.
        assert!(matches!(
            store.backfill_block(8).await,
            Err(Error::Corrupt(_))
        ));
        assert!(store.backfill_block(9).await.unwrap().is_some());
        assert!(receipts_verify(&receipt(&store, 12).await, 12));
        store.hooks.hide_retained = Some(12);
        assert!(matches!(
            store.receipt_inputs(12).await,
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(
            store.receipt_inputs(8).await,
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(
            store.state_inputs(&account(1)).await,
            Err(Error::Corrupt(_))
        ));
        assert!(matches!(
            store.backfill_block(12).await,
            Err(Error::Corrupt(_))
        ));
        // Below the floor, a missing block is only expired; above the tip there is none.
        store.hooks.hide_retained = None;
        assert_eq!(store.receipt_inputs(3).await.unwrap().err(), Some(Expired));
        assert!(store.backfill_block(3).await.unwrap().is_none());
        assert!(store.backfill_block(13).await.unwrap().is_none());
    });
}
