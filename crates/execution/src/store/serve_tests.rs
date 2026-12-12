//! P1, P4: proof inputs are read at the published tip, owned by the job, and unaffected by later
//! commits and pruning. Each set is verified here as the wallet would, with Commonware's
//! verifiers.

use super::{serve::*, tests::*, *};
use crate::{
    history,
    receipts::{self, Receipt},
    state::{Encoding, Key, Value, scheme1},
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
fn receipts_verify(inputs: &ReceiptInputs, height: u64) -> bool {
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
fn state_verifies(inputs: &StateInputs, account: &Key) -> Option<Option<Value>> {
    if scheme1(&inputs.qmdb_root) != hdr(&inputs.anchor).state_root {
        return None;
    }
    match &inputs.evidence {
        StateEvidence::Present(p, v) => p
            .verify::<Sha256, Encoding>(account.clone(), v.clone(), &inputs.qmdb_root)
            .then(|| Some(v.clone())),
        StateEvidence::Absent(p) => p
            .verify::<Sha256>(account, &inputs.qmdb_root)
            .then_some(None),
    }
}

async fn receipt(store: &TestStore, height: u64) -> ReceiptInputs {
    store.receipt_inputs(height).await.unwrap().unwrap()
}

async fn committed(ctx: &Ctx, blocks: &[Block], to: usize) -> TestStore {
    let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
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

/// The anchor during a commit: inputs taken while the next block is certified but not finalized
/// are at the published tip, and still verify after that block commits; inputs taken after are
/// at the new tip.
#[test]
fn inputs_at_published_tip_across_commit() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store = committed(&ctx, &blocks, 4).await;
        let store = certify(store, &blocks[5]).await;
        let (present, absent) = (key(1), key(9_999));
        let before = (
            receipt(&store, 2).await,
            receipt(&store, 4).await,
            store.state_inputs(&present).await.unwrap(),
            store.state_inputs(&absent).await.unwrap(),
        );
        assert_eq!(before.0.anchor, blocks[4].header);
        assert_eq!(before.2.anchor, blocks[4].header);
        let value = store.state().get(&present).await.unwrap();
        assert!(value.is_some());

        let store = finalize(store, &blocks[5]).await;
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
        let now = store.state().get(&present).await.unwrap();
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
        let blocks = build(&ctx, "ref", &linear(11)).await;
        let store = committed(&ctx, &blocks, 9).await;
        let kind1 = receipt(&store, 2).await;
        let kind0 = receipt(&store, 9).await;
        // Sections of four in tests: m = 9 keeps 8–9 in the archive and MMR leaves from 9.
        let store = store.prune_retained(100).await.unwrap();
        let store = extend(store, &blocks[10..12]).await;
        assert!(receipts_verify(&kind1, 2));
        assert!(receipts_verify(&kind0, 9));
        assert_eq!(store.receipt_inputs(2).await.unwrap().err(), Some(Expired));
        assert!(store.retained(8).await.unwrap().is_some());
        assert_eq!(store.receipt_inputs(8).await.unwrap().err(), Some(Expired));
        assert!(receipts_verify(&receipt(&store, 9).await, 9));
        drop(store);
        // Pruned history reopens, and still proves what it kept.
        let (store, _) = TestStore::open(ctx.child("open"), &layout("node"), &BTreeMap::new())
            .await
            .unwrap();
        assert!(receipts_verify(&receipt(&store, 9).await, 9));
        assert_eq!(store.receipt_inputs(8).await.unwrap().err(), Some(Expired));
    });
}
