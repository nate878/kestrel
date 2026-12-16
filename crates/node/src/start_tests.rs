//! The node's start (network D2; signer K1, K3; execution AP6), on test stores.

use super::*;
use commonware_codec::{Encode as _, varint::UInt};
use commonware_cryptography::certificate::Signers;
use commonware_runtime::{Runner as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::Participant;
use kestrel_consensus::certificate::Certificate;
use kestrel_consensus::key::VoteSignature;
use kestrel_crypto::composite::SIGNATURE_LEN;
use kestrel_execution::store::testing::{TestStore, layout};
use kestrel_execution::store::testing_chain::genesis;
use kestrel_protocol::genesis::Genesis;
use kestrel_signer::{Binding, Reason, Record};
use std::time::Duration;

type Ctx = deterministic::Context;

fn config(g: &Genesis, votes: bool) -> Config<EightCap, commonware_parallel::Sequential> {
    Config {
        layout: layout("node"),
        genesis: g.encode(),
        votes,
        charge: None,
        begin: Begin::Genesis,
    }
}

async fn create_store(ctx: &Ctx, g: &Genesis) {
    TestStore::create(ctx.child("create"), &layout("node"), &g.encode())
        .await
        .unwrap();
}

/// A provisioned voter's record: a key bound to `chain` that has not voted.
async fn create_record(ctx: &Ctx, chain: [u8; 32]) {
    let provisioned = Record::provision(ctx.child("provision")).await.unwrap();
    provisioned.bind(chain).await.unwrap();
}

async fn binding(ctx: &Ctx) -> Option<Binding> {
    Record::open(ctx.child("check")).await.unwrap().binding()
}

fn chain_of(g: &Genesis) -> [u8; 32] {
    kestrel_protocol::genesis::chain_id(&g.encode()).0
}

#[test]
fn start_refuses_other_genesis() {
    deterministic::Runner::default().start(|ctx| async move {
        create_store(&ctx, &genesis(4, 1)).await;
        let other = genesis(5, 1);
        let refused = start(ctx.child("other"), config(&other, false)).await;
        let Err(Stop::OtherChain { stored, expected }) = refused else {
            unreachable!("expected OtherChain, got {:?}", refused.err());
        };
        assert_eq!(stored.0, chain_of(&genesis(4, 1)));
        assert_eq!(expected.0, chain_of(&other));
        // The same genesis starts.
        let running = start(ctx.child("same"), config(&genesis(4, 1), false))
            .await
            .unwrap();
        assert_eq!(running.chain_id.0, chain_of(&genesis(4, 1)));
        assert!(running.key.is_none());
    });
    // A voter: the wrong genesis stops it at the stores' check, before K1, so its key survives
    // (network D2).
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        create_store(&ctx, &g).await;
        create_record(&ctx, chain_of(&g)).await;
        let refused = start(ctx.child("other"), config(&genesis(5, 1), true)).await;
        assert!(
            matches!(refused, Err(Stop::OtherChain { .. })),
            "{:?}",
            refused.err()
        );
        let record = Record::open(ctx.child("check")).await.unwrap();
        assert!(record.has_key(), "the voter's key was retired");
        assert!(
            record
                .binding()
                .is_some_and(|b| b.chain_id == chain_of(&g) && !b.voted)
        );
    });
}

#[test]
fn start_never_creates() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        // No stores: refused, and refused again, so the first attempt created nothing.
        for attempt in ["first", "second"] {
            let refused = start(ctx.child(attempt), config(&g, false)).await;
            assert!(
                matches!(refused, Err(Stop::Store(_))),
                "{:?}",
                refused.err()
            );
        }
        assert_absent(
            &ctx,
            &["node-state-config", "node-boundary", "node-wal", "signer"],
        )
        .await;
        // A voter with neither: refused for its record before the stores are touched.
        let refused = start(ctx.child("voter"), config(&g, true)).await;
        assert!(
            matches!(refused, Err(Stop::Signer(kestrel_signer::Error::Missing))),
            "{:?}",
            refused.err()
        );
        assert_absent(
            &ctx,
            &["node-state-config", "node-boundary", "node-wal", "signer"],
        )
        .await;
        // The record alone does not start a voter without its stores.
        create_record(&ctx, chain_of(&g)).await;
        let refused = start(ctx.child("record_only"), config(&g, true)).await;
        assert!(
            matches!(refused, Err(Stop::Store(_))),
            "{:?}",
            refused.err()
        );
    });
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        create_store(&ctx, &g).await;
        // A voter whose record is missing is refused, every time.
        for attempt in ["first", "second"] {
            let refused = start(ctx.child(attempt), config(&g, true)).await;
            assert!(
                matches!(refused, Err(Stop::Signer(kestrel_signer::Error::Missing))),
                "{:?}",
                refused.err()
            );
        }
        assert_absent(&ctx, &["signer"]).await;
    });
}

/// None of `partitions` exists: a refused start created nothing.
async fn assert_absent(ctx: &Ctx, partitions: &[&str]) {
    use commonware_runtime::Storage as _;
    for p in partitions {
        let scanned = ctx.scan(p).await;
        assert!(
            matches!(scanned, Err(commonware_runtime::Error::PartitionMissing(_))),
            "{p}: {scanned:?}"
        );
    }
}

#[test]
fn retired_key_exits_with_its_message() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        create_store(&ctx, &g).await;
        create_record(&ctx, [0x55; 32]).await;
        let stop = start(ctx.child("start"), config(&g, true))
            .await
            .err()
            .unwrap();
        assert!(
            matches!(stop, Stop::Retired(Reason::OtherChain)),
            "{stop:?}"
        );
        assert_eq!(stop.to_string(), Reason::OtherChain.to_string());
        // K5 ran: the record keeps BINDING without KEY.
        let record = Record::open(ctx.child("check")).await.unwrap();
        assert!(!record.has_key());
    });
}

/// Signer K1 step 0: a provisioned record that was never bound stops the node, and keeps its
/// key unbound.
#[test]
fn unbound_record_stops_the_node() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        create_store(&ctx, &g).await;
        drop(Record::provision(ctx.child("provision")).await.unwrap());
        let stop = start(ctx.child("start"), config(&g, true))
            .await
            .err()
            .unwrap();
        assert!(matches!(stop, Stop::Unbound), "{stop:?}");
        assert_eq!(stop.to_string(), "this key is not bound to a chain yet");
        let record = Record::open(ctx.child("check")).await.unwrap();
        assert!(record.has_key() && record.is_unbound());
    });
}

#[test]
fn voter_starts_with_its_key() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        create_store(&ctx, &g).await;
        create_record(&ctx, chain_of(&g)).await;
        let running = start(ctx.child("start"), config(&g, true)).await.unwrap();
        assert!(running.key.is_some());
        assert!(running.synced.is_none());
    });
}

/// BINDING after a voter starts and its cell is raised to each of `raises` in turn, read after
/// a restart (the record's task holds the record while the node runs).
fn binding_after(raises: &'static [u64]) -> (Option<Binding>, [u8; 32]) {
    let g = genesis(4, 1);
    let chain = chain_of(&g);
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        create_store(&ctx, &g).await;
        create_record(&ctx, chain).await;
        let running = start(ctx.child("start"), config(&g, true)).await.unwrap();
        for &epoch in raises {
            running.cell.raise(epoch);
            ctx.sleep(Duration::from_millis(10)).await;
        }
    });
    let read =
        deterministic::Runner::from(checkpoint).start(|ctx| async move { binding(&ctx).await });
    (read, chain)
}

#[test]
fn record_follows_the_cell() {
    let at = |chain, voted, epoch| {
        Some(Binding {
            chain_id: chain,
            voted,
            last_voted_epoch: epoch,
        })
    };
    let (read, chain) = binding_after(&[]);
    assert_eq!(read, at(chain, false, 0));
    // Raised twice to 2, then to 1: BINDING moves to 2 and never back.
    let (read, chain) = binding_after(&[2, 2, 1]);
    assert_eq!(read, at(chain, true, 2));
    let (read, chain) = binding_after(&[2, 4]);
    assert_eq!(read, at(chain, true, 4));
}

/// A finalization at `view` of epoch 0, as CW encodes it, with a zero signature (nothing here
/// verifies it).
pub(crate) fn finalization(view: u64) -> Finalized {
    let mut bytes: Vec<u8> = [UInt(0u64), UInt(view), UInt(view - 1)]
        .iter()
        .flat_map(|v| v.encode())
        .collect();
    let mut payload = [0u8; 100];
    payload[..32].copy_from_slice(&[view as u8; 32]);
    // The coding config CW's decoder requires: one minimum and one extra shard.
    payload[96..].copy_from_slice(&[0, 1, 0, 1]);
    bytes.extend_from_slice(&payload);
    let certificate = Certificate {
        signers: Signers::new(1, [Participant::new(0)]).unwrap(),
        signatures: vec![VoteSignature([0; SIGNATURE_LEN])],
    };
    bytes.extend_from_slice(&certificate.encode());
    decode_synced(&bytes).unwrap()
}

#[test]
fn ap6_starts_from_the_newer_finalization() {
    let view = |f: Option<Finalized>| f.map(|f| f.round().view().get());
    assert_eq!(view(floor(None, None)), None);
    assert_eq!(view(floor(Some(finalization(5)), None)), Some(5));
    assert_eq!(view(floor(None, Some(finalization(7)))), Some(7));
    assert_eq!(
        view(floor(Some(finalization(5)), Some(finalization(7)))),
        Some(7)
    );
    assert_eq!(
        view(floor(Some(finalization(9)), Some(finalization(7)))),
        Some(9)
    );
}

#[test]
fn synced_finalization_that_does_not_decode_is_corrupt() {
    assert!(matches!(decode_synced(&[1, 2, 3]), Err(Stop::Corrupt(_))));
}

/// Every storage write and sync fails from now on, as on a disk that fails.
fn fail_storage(ctx: &Ctx) {
    use commonware_runtime::deterministic::{FaultConfig, WriteConfig};
    use commonware_utils::probability;
    *ctx.storage_fault_config().write() = FaultConfig {
        write_rate: Some(WriteConfig {
            failure_rate: probability!(1.0),
            retention_rate: probability!(0.0),
            mode: commonware_runtime::deterministic::PartialWriteMode::Prefix,
        }),
        sync_rate: Some(probability!(1.0)),
        remove_rate: Some(probability!(1.0)),
        resize_rate: None,
        ..FaultConfig::default()
    };
}

/// A failed K3 write resolves `stopped()` with the record's error, and the node stops (deferred
/// from 6c's Codex rounds).
#[test]
fn record_write_failure_stops_the_node() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        create_store(&ctx, &g).await;
        create_record(&ctx, chain_of(&g)).await;
        let running = start(ctx.child("start"), config(&g, true)).await.unwrap();
        fail_storage(&ctx);
        running.cell.raise(0);
        let stop = running.stopped().await;
        assert!(
            matches!(stop, Stop::Signer(kestrel_signer::Error::Metadata { .. })),
            "{stop:?}"
        );
    });
}

/// A failed store request stops the store, which resolves `stopped()` (deferred from 6c's
/// Codex rounds). The retention task's prune is such a request and fails the same way (the
/// worker's error fires the store's stop signal; `retain` then ends), but its first storage
/// write comes only past `PRUNE_PERIOD` (2^18) committed heights, so a delivery fails here.
#[test]
fn store_failure_stops_the_node() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(4, 1);
        let blocks = crate::store::tests::reference(&ctx, &g).await;
        create_store(&ctx, &g).await;
        let running = start(ctx.child("start"), config(&g, false)).await.unwrap();
        fail_storage(&ctx);
        assert!(running.store.deliver(&blocks[0]).await.is_err());
        let stop = running.stopped().await;
        assert!(matches!(stop, Stop::Fatal(_)), "{stop:?}");
    });
}
