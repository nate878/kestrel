//! K5 retirement, with a stop at each record sync. A stop is the end of a
//! deterministic run: its unsynced writes are lost.

use super::*;
use crate::Startup;
use crate::record::decode_key;
use crate::record::tests::{
    CHAIN, SECRET, binding_value, contains, damage, key_value, raw_blobs, write_raw,
};
use commonware_runtime::{Runner as _, deterministic};
use kestrel_crypto::composite::{CompositePublicKey, CompositePurpose, CompositeSigningKey};

const OLD: [u8; 64] = SECRET;

fn public(secret: &[u8; 64]) -> CompositePublicKey {
    CompositeSigningKey::from_bytes(secret, CompositePurpose::ValidatorConsensus)
        .unwrap()
        .public_key()
}

/// The public key of the KEY the record holds.
fn stored_public(record: &Record<deterministic::Context>) -> CompositePublicKey {
    let v = record.meta.as_ref().unwrap().get(&KEY).unwrap();
    public(&decode_key(v).unwrap())
}

/// Runs `f` on a record holding KEY = `OLD` and BINDING (c, 1, 3), then stops. Returns what a
/// restart finds.
fn stop_after<F, Fut>(f: F) -> deterministic::Checkpoint
where
    F: FnOnce(Record<deterministic::Context>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        write_raw(
            &ctx,
            &[(1, key_value(&OLD)), (2, binding_value(CHAIN, 1, 3))],
        )
        .await;
        f(Record::open(ctx.child("record")).await.unwrap()).await;
    });
    checkpoint
}

/// Reopens the record after a stop and runs `f` on it.
fn after<F, Fut>(checkpoint: deterministic::Checkpoint, f: F)
where
    F: FnOnce(deterministic::Context, Record<deterministic::Context>) -> Fut + Send + 'static,
    Fut: Future<Output = ()> + Send,
{
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        let record = Record::open(ctx.child("reopen")).await.unwrap();
        f(ctx, record).await;
    });
}

fn retired(record: &Record<deterministic::Context>, binding: Binding) {
    assert!(!record.has_key());
    assert_eq!(record.binding(), Some(binding));
}

const VOTED: Binding = Binding {
    chain_id: CHAIN,
    voted: true,
    last_voted_epoch: 3,
};

#[test]
fn retired_key_absent_from_both_copies() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        write_raw(
            &ctx,
            &[(1, key_value(&OLD)), (2, binding_value(CHAIN, 1, 3))],
        )
        .await;
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        record.retire(CHAIN).await.unwrap();
        assert!(!record.has_key());
        drop(record);
        // Before any reopen, which could reset a copy.
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
    after(checkpoint, |ctx, record| async move {
        retired(&record, VOTED);
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

#[test]
fn retire_key_without_binding_leaves_marker() {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        write_raw(&ctx, &[(1, key_value(&OLD))]).await;
        let mut record = Record::open(ctx.child("record")).await.unwrap();
        record.retire(CHAIN).await.unwrap();
    });
    after(checkpoint, |ctx, record| async move {
        retired(&record, Binding::unvoted(CHAIN));
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

#[test]
fn interrupted_retirement_completes_on_retire() {
    // After a reopen CW's handle holds nothing modified: the retirement's write must still
    // rewrite the older copy, which may hold KEY.
    let checkpoint = stop_after(|mut record| async move {
        record.retire_one_sync(CHAIN).await.unwrap();
    });
    after(checkpoint, |ctx, mut record| async move {
        record.retire(CHAIN).await.unwrap();
        retired(&record, VOTED);
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

#[test]
fn interrupted_retirement_leaves_key_in_older_copy() {
    // Control: the stop really leaves KEY in one copy, so the tests above can fail.
    let checkpoint = stop_after(|mut record| async move {
        record.retire_one_sync(CHAIN).await.unwrap();
    });
    after(checkpoint, |ctx, record| async move {
        retired(&record, VOTED);
        drop(record);
        assert!(contains(&raw_blobs(&ctx).await, &OLD));
    });
}

/// What a reopened record holds: KEY's public key and BINDING.
fn state(record: &Record<deterministic::Context>) -> (Option<CompositePublicKey>, Option<Binding>) {
    let key = record.has_key().then(|| stored_public(record));
    (key, record.binding())
}

#[test]
fn every_write_survives_one_damaged_copy() {
    // Each write: K3's vote, a retirement (K7 and K8: `provision_tests`). The expected record is
    // stated, not read back from the handle.
    for write in 1..3u8 {
        for copy in [b"left".as_slice(), b"right"] {
            deterministic::Runner::default().start(|ctx| async move {
                write_raw(
                    &ctx,
                    &[(1, key_value(&OLD)), (2, binding_value(CHAIN, 1, 3))],
                )
                .await;
                let mut record = Record::open(ctx.child("record")).await.unwrap();
                let expected = match write {
                    1 => {
                        let Startup::Vote(_) = record.start(CHAIN, 4).await.unwrap() else {
                            unreachable!("a voting key at a later epoch votes")
                        };
                        record.record_vote(4).await.unwrap();
                        let voted = Binding {
                            last_voted_epoch: 4,
                            ..VOTED
                        };
                        (Some(public(&OLD)), Some(voted))
                    }
                    _ => {
                        record.retire(CHAIN).await.unwrap();
                        (None, Some(VOTED))
                    }
                };
                drop(record);
                damage(&ctx, copy).await;
                let record = Record::open(ctx.child("reopen")).await.unwrap();
                assert_eq!(state(&record), expected, "write {write}, copy {copy:?}");
            });
        }
    }
}
