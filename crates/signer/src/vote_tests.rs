//! K3: the first own vote of an epoch is recorded in BINDING, forward only, by a full write.

use super::*;
use crate::record::Binding;
use crate::record::tests::{CHAIN, SECRET, binding_value, key_value, raw_blobs, write_raw};
use crate::start::{Startup, journal_partition};
use commonware_runtime::{Blob as _, Runner as _, Storage as _, deterministic};

/// A voting record with BINDING (CHAIN, `voted`, `epoch`), and `journal`'s partition holding
/// a blob; `start` at `at` has returned `Vote`.
async fn voting(
    ctx: &deterministic::Context,
    voted: u8,
    epoch: u64,
    at: u64,
) -> Record<deterministic::Context> {
    write_raw(
        ctx,
        &[
            (1, key_value(&SECRET)),
            (2, binding_value(CHAIN, voted, epoch)),
        ],
    )
    .await;
    // The voter writes its journal after K1, except one K1 step 5 already requires (BINDING
    // names this epoch); K1 step 6 would otherwise record the vote at start.
    let journal = journal_partition(&CHAIN, at);
    let required = voted == 1 && epoch == at;
    if required {
        ctx.open(&journal, b"0").await.unwrap();
    }
    let mut record = Record::open(ctx.child("record")).await.unwrap();
    assert!(matches!(
        record.start(CHAIN, at).await.unwrap(),
        Startup::Vote(_)
    ));
    if !required {
        ctx.open(&journal, b"0").await.unwrap();
    }
    record
}

fn voted_in(epoch: u64) -> Option<Binding> {
    Some(Binding {
        chain_id: CHAIN,
        voted: true,
        last_voted_epoch: epoch,
    })
}

#[test]
fn binding_written_once_per_epoch() {
    deterministic::Runner::default().start(|ctx| async move {
        let mut record = voting(&ctx, 0, 0, 0).await;
        record.record_vote(0).await.unwrap();
        assert_eq!(record.binding(), voted_in(0));
        drop(record);
        let before = raw_blobs(&ctx).await;
        let mut record = Record::open(ctx.child("reopen")).await.unwrap();
        assert_eq!(record.binding(), voted_in(0));
        assert!(matches!(
            record.start(CHAIN, 0).await.unwrap(),
            Startup::Vote(_)
        ));
        record.record_vote(0).await.unwrap();
        drop(record);
        assert_eq!(
            raw_blobs(&ctx).await,
            before,
            "a second vote in epoch 0 wrote"
        );
    });
}

#[test]
fn binding_never_moves_back() {
    deterministic::Runner::default().start(|ctx| async move {
        let mut record = voting(&ctx, 1, 2, 2).await;
        record.record_vote(1).await.unwrap();
        assert_eq!(record.binding(), voted_in(2));
        record.record_vote(3).await.unwrap();
        assert_eq!(record.binding(), voted_in(3));
    });
}

#[test]
fn binding_crash_before_sync_still_starts() {
    // A stop before the write, and between its two syncs: K1 still starts (AR4's window).
    for syncs in 0..2 {
        let (_, checkpoint) =
            deterministic::Runner::default().start_and_recover(move |ctx| async move {
                let mut record = voting(&ctx, 0, 0, 0).await;
                record.stage_vote(0).unwrap();
                for _ in 0..syncs {
                    record.sync("test").await.unwrap();
                }
            });
        deterministic::Runner::from(checkpoint).start(|ctx| async move {
            let mut record = Record::open(ctx.child("reopen")).await.unwrap();
            assert!(matches!(
                record.start(CHAIN, 0).await.unwrap(),
                Startup::Vote(_)
            ));
        });
    }
}

#[test]
fn binding_survives_one_damaged_copy() {
    for copy in [b"left".as_slice(), b"right"] {
        deterministic::Runner::default().start(|ctx| async move {
            let mut record = voting(&ctx, 0, 0, 0).await;
            record.record_vote(0).await.unwrap();
            drop(record);
            let (blob, len) = ctx.open(crate::PARTITION, copy).await.unwrap();
            assert!(len > 12);
            blob.write_at(10, vec![0xff, 0x00], Default::default())
                .await
                .unwrap();
            blob.sync().await.unwrap();
            drop(blob);
            let record = Record::open(ctx.child("reopen")).await.unwrap();
            assert_eq!(record.binding(), voted_in(0), "copy {copy:?}");
        });
    }
}

#[test]
fn record_vote_needs_a_voting_key() {
    deterministic::Runner::default().start(|ctx| async move {
        // A provisioned, unbound record: K1 never authorized it.
        drop(Record::provision(ctx.child("provision")).await.unwrap());
        let mut record = Record::open(ctx.child("open")).await.unwrap();
        assert!(matches!(
            record.record_vote(0).await,
            Err(Error::Corrupt { .. })
        ));
    });
}

#[test]
fn record_vote_needs_start_to_authorize() {
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(
            &ctx,
            &[(1, key_value(&SECRET)), (2, binding_value(CHAIN, 0, 0))],
        )
        .await;
        // Opened but not started: K1 has not authorized this key.
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        assert!(matches!(
            record.record_vote(0).await,
            Err(Error::Corrupt { .. })
        ));
        // Started, then retired: no longer a voting key.
        assert!(matches!(
            record.start(CHAIN, 0).await.unwrap(),
            Startup::Vote(_)
        ));
        record.retire(CHAIN).await.unwrap();
        assert!(matches!(
            record.record_vote(0).await,
            Err(Error::Corrupt { .. })
        ));
    });
}

#[test]
fn older_epoch_vote_leaves_both_copies_unchanged() {
    deterministic::Runner::default().start(|ctx| async move {
        let record = voting(&ctx, 1, 2, 2).await;
        drop(record);
        let before = raw_blobs(&ctx).await;
        let mut record = Record::open(ctx.child("reopen")).await.unwrap();
        assert!(matches!(
            record.start(CHAIN, 2).await.unwrap(),
            Startup::Vote(_)
        ));
        record.record_vote(1).await.unwrap();
        record.record_vote(2).await.unwrap();
        drop(record);
        assert_eq!(raw_blobs(&ctx).await, before);
    });
}

#[test]
fn binding_at_epoch_transition_survives_each_stop() {
    // BINDING (c, 1, 1), first vote of epoch 2 with its journal synced: a stop before the write,
    // between its syncs and after both. Each restart starts, with BINDING exactly 1 or 2.
    for syncs in 0..3 {
        let (_, checkpoint) =
            deterministic::Runner::default().start_and_recover(move |ctx| async move {
                let mut record = voting(&ctx, 1, 1, 2).await;
                record.stage_vote(2).unwrap();
                for _ in 0..syncs {
                    record.sync("test").await.unwrap();
                }
            });
        deterministic::Runner::from(checkpoint).start(move |ctx| async move {
            let mut record = Record::open(ctx.child("reopen")).await.unwrap();
            let expected = if syncs == 0 { voted_in(1) } else { voted_in(2) };
            assert_eq!(record.binding(), expected, "after {syncs} syncs");
            assert!(matches!(
                record.start(CHAIN, 2).await.unwrap(),
                Startup::Vote(_)
            ));
        });
    }
}

#[test]
fn record_vote_refused_after_retired_or_replaced() {
    // K1 retires the key (another chain): the same handle records nothing.
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(
            &ctx,
            &[(1, key_value(&SECRET)), (2, binding_value([1; 32], 0, 0))],
        )
        .await;
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        assert!(matches!(
            record.start(CHAIN, 0).await.unwrap(),
            Startup::Retired(_)
        ));
        assert!(matches!(
            record.record_vote(0).await,
            Err(Error::Corrupt { .. })
        ));
    });
    // An authorized key replaced by `new_key`: the new key is not authorized until K1 runs.
    deterministic::Runner::default().start(|ctx| async move {
        let mut record = voting(&ctx, 0, 0, 0).await;
        record.new_key(CHAIN).await.unwrap();
        assert!(matches!(
            record.record_vote(0).await,
            Err(Error::Corrupt { .. })
        ));
        // A fresh epoch, with no journal yet, so K1 step 6 writes nothing and K3's write is
        // the one that records the vote.
        assert!(matches!(
            record.start(CHAIN, 1).await.unwrap(),
            Startup::Vote(_)
        ));
        assert!(record.binding().is_some_and(|b| !b.voted));
        record.record_vote(1).await.unwrap();
        assert_eq!(record.binding(), voted_in(1));
    });
}

/// K1 step 6's journal listing fails: `start` returns the error, and the handle stays
/// unauthorized, so it records no vote.
#[test]
fn failed_journal_listing_leaves_the_key_unauthorized() {
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(
            &ctx,
            &[(1, key_value(&SECRET)), (2, binding_value(CHAIN, 0, 0))],
        )
        .await;
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        ctx.storage_fault_config().write().scan_rate =
            Some(commonware_utils::Probability::new(1, 1).unwrap());
        assert!(record.start(CHAIN, 0).await.is_err());
        *ctx.storage_fault_config().write() = Default::default();
        assert!(matches!(
            record.record_vote(0).await,
            Err(Error::Corrupt { .. })
        ));
    });
}
