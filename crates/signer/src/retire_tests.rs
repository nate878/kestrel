//! K5 retirement and K6's new key, with a stop at each record sync. A stop is the end of a
//! deterministic run: its unsynced writes are lost.

use super::*;
use crate::record::decode_key;
use crate::record::tests::{
    CHAIN, SECRET, binding_value, contains, damage, key_value, raw_blobs, write_raw,
};
use commonware_runtime::{Runner as _, deterministic};
use kestrel_crypto::composite::CompositePurpose;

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
fn interrupted_retirement_resumes_on_rotate_key() {
    let checkpoint = stop_after(|mut record| async move {
        record.retire_one_sync(CHAIN).await.unwrap();
    });
    after(checkpoint, |ctx, mut record| async move {
        // The first sync is durable: the record is a retirement's marker, though one copy may hold KEY.
        retired(&record, VOTED);
        let new = record.new_key(CHAIN).await.unwrap();
        assert_ne!(new, public(&OLD));
        assert_eq!(stored_public(&record), new);
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

#[test]
fn rotate_key_continues_after_retirement() {
    let checkpoint = stop_after(|mut record| async move {
        record.retire(CHAIN).await.unwrap();
        let new = record.new_key(CHAIN).await.unwrap();
        assert_ne!(new, public(&OLD));
    });
    after(checkpoint, |_, record| async move {
        assert!(record.has_key());
        assert_eq!(record.binding(), Some(Binding::unvoted(CHAIN)));
    });
}

#[test]
fn rotate_key_never_reuses_existing_key() {
    let checkpoint = stop_after(|mut record| async move {
        let new = record.new_key(CHAIN).await.unwrap();
        assert_ne!(new, public(&OLD));
        assert_eq!(stored_public(&record), new);
    });
    after(checkpoint, |ctx, record| async move {
        assert!(record.has_key());
        assert_eq!(record.binding(), Some(Binding::unvoted(CHAIN)));
        assert_ne!(stored_public(&record), public(&OLD));
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

#[test]
fn rotate_key_crash_before_record_sync() {
    // A voting record: the old key was retired durably first, so it never comes back.
    let checkpoint = stop_after(|mut record| async move {
        record.stage_new_key(CHAIN).await.unwrap();
    });
    after(checkpoint, |ctx, record| async move {
        retired(&record, VOTED);
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
    // A new record: the stop leaves it empty, which opens as lost (provisioning discards it).
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let mut record = Record::create(ctx.child("create")).await.unwrap();
        record.stage_new_key(CHAIN).await.unwrap();
    });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        assert!(matches!(
            Record::open(ctx.child("reopen")).await,
            Err(Error::Missing)
        ));
    });
}

#[test]
fn rotate_key_after_interrupted_retirement() {
    // A stop between the retirement's two syncs: the older copy may still hold KEY.
    let checkpoint = stop_after(|mut record| async move {
        record.retire_one_sync(CHAIN).await.unwrap();
    });
    after(checkpoint, |ctx, mut record| async move {
        record.new_key(CHAIN).await.unwrap();
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

#[test]
fn provisioning_writes_key_and_binding() {
    deterministic::Runner::default().start(|ctx| async move {
        let mut record = Record::create(ctx.child("create")).await.unwrap();
        let new = record.new_key(CHAIN).await.unwrap();
        drop(record);
        let record = Record::open(ctx.child("open")).await.unwrap();
        assert_eq!(stored_public(&record), new);
        assert_eq!(record.binding(), Some(Binding::unvoted(CHAIN)));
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

#[test]
fn rotation_after_interrupted_retirement_rewrites_first() {
    // A stop between the retirement's syncs, then a reopen and a rotation stopped before its
    // own write: the rotation already rewrote the retirement, so neither copy holds the old key.
    let checkpoint = stop_after(|mut record| async move {
        record.retire_one_sync(CHAIN).await.unwrap();
    });
    let (_, checkpoint) =
        deterministic::Runner::from(checkpoint).start_and_recover(|ctx| async move {
            let mut record = Record::open(ctx.child("reopen")).await.unwrap();
            record.stage_new_key(CHAIN).await.unwrap();
        });
    after(checkpoint, |ctx, record| async move {
        retired(&record, VOTED);
        drop(record);
        assert!(!contains(&raw_blobs(&ctx).await, &OLD));
    });
}

/// What a reopened record holds: KEY's public key and BINDING.
fn state(record: &Record<deterministic::Context>) -> (Option<CompositePublicKey>, Option<Binding>) {
    let key = record.has_key().then(|| stored_public(record));
    (key, record.binding())
}

#[test]
fn every_write_survives_one_damaged_copy() {
    // Each write: provisioning's new key, a rotation's new key, a retirement. The expected record
    // is stated, not read back from the handle.
    for write in 0..3u8 {
        for copy in [b"left".as_slice(), b"right"] {
            deterministic::Runner::default().start(|ctx| async move {
                let mut record = if write == 0 {
                    Record::create(ctx.child("create")).await.unwrap()
                } else {
                    write_raw(
                        &ctx,
                        &[(1, key_value(&OLD)), (2, binding_value(CHAIN, 1, 3))],
                    )
                    .await;
                    Record::open(ctx.child("record")).await.unwrap()
                };
                let expected = match write {
                    0 | 1 => {
                        let new = record.new_key(CHAIN).await.unwrap();
                        (Some(new), Some(Binding::unvoted(CHAIN)))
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
