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
    ctx.open(&journal_partition(&CHAIN, at), b"0")
        .await
        .unwrap();
    let mut record = Record::open(ctx.child("record")).await.unwrap();
    assert!(matches!(
        record.start(CHAIN, at).await.unwrap(),
        Startup::Vote(_)
    ));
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
        let mut record = Record::create(ctx.child("create")).await.unwrap();
        assert!(matches!(
            record.record_vote(0).await,
            Err(Error::Corrupt { .. })
        ));
    });
}
