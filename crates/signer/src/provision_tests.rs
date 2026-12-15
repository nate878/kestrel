//! K7 provisioning and K8's bind (signer spec; decision 0054, D-1), with a stop at each sync.

use super::*;
use crate::record::tests::{CHAIN, SECRET, binding_value, damage, key_value, write_raw};
use crate::{Binding, Reason, Startup};
use commonware_runtime::{Runner as _, Storage as _, deterministic};

/// What a reopened record holds: (KEY, UNBOUND, BINDING).
fn read(record: &Record<deterministic::Context>) -> (bool, bool, Option<Binding>) {
    (record.has_key(), record.is_unbound(), record.binding())
}

#[test]
fn provision_exports_only_the_public_key() {
    deterministic::Runner::default().start(|ctx| async move {
        let provisioned = Record::provision(ctx.child("provision")).await.unwrap();
        let public = provisioned.public_key().clone();
        drop(provisioned);
        let record = Record::open(ctx.child("open")).await.unwrap();
        assert_eq!(read(&record), (true, true, None));
        assert_eq!(record.stored_public().unwrap(), public);
    });
}

#[test]
fn provision_refuses_existing_record() {
    deterministic::Runner::default().start(|ctx| async move {
        drop(Record::provision(ctx.child("first")).await.unwrap());
        assert!(matches!(
            Record::provision(ctx.child("second")).await,
            Err(Error::Exists)
        ));
    });
}

#[test]
fn unbound_record_never_starts() {
    deterministic::Runner::default().start(|ctx| async move {
        drop(Record::provision(ctx.child("provision")).await.unwrap());
        let mut record = Record::open(ctx.child("open")).await.unwrap();
        let decision = record.start(CHAIN, 0).await.unwrap();
        assert!(matches!(decision, Startup::Unbound), "{decision:?}");
        // The key is kept, still unbound, and no journal was touched.
        assert_eq!(read(&record), (true, true, None));
        assert!(
            ctx.scan(&crate::journal_partition(&CHAIN, 0))
                .await
                .unwrap_or_default()
                .is_empty()
        );
    });
}

#[test]
fn bind_writes_binding_once() {
    deterministic::Runner::default().start(|ctx| async move {
        let provisioned = Record::provision(ctx.child("provision")).await.unwrap();
        let public = provisioned.public_key().clone();
        provisioned.bind(CHAIN).await.unwrap();
        let mut record = Record::open(ctx.child("open")).await.unwrap();
        assert_eq!(read(&record), (true, false, Some(Binding::unvoted(CHAIN))));
        let Startup::Vote(key) = record.start(CHAIN, 0).await.unwrap() else {
            unreachable!("a bound key votes")
        };
        assert_eq!(key.public_key(), public);
    });
}

/// K8 runs on the only handle: while `Provisioned` lives, CW refuses a second open of the
/// record's blobs (CW `runtime/src/lib.rs:760-767`, `BlobAlreadyOpen`), so no other handle can
/// retire the key for `bind` to write back.
#[test]
fn record_cannot_open_while_provisioned() {
    deterministic::Runner::default().start(|ctx| async move {
        let provisioned = Record::provision(ctx.child("provision")).await.unwrap();
        let second = Record::open(ctx.child("second")).await;
        assert!(
            matches!(
                &second,
                Err(Error::Metadata {
                    source: commonware_storage::metadata::Error::Runtime(
                        commonware_runtime::Error::BlobAlreadyOpen(..)
                    ),
                    ..
                })
            ),
            "{second:?}"
        );
        drop(second);
        provisioned.bind(CHAIN).await.unwrap();
        let record = Record::open(ctx.child("open")).await.unwrap();
        assert_eq!(read(&record), (true, false, Some(Binding::unvoted(CHAIN))));
    });
}

#[test]
fn unbound_without_key_is_corrupt() {
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &[(3, Vec::new())]).await;
        assert!(matches!(
            Record::open(ctx.child("open")).await,
            Err(Error::Corrupt { .. })
        ));
    });
}

#[test]
fn unbound_with_binding_is_corrupt() {
    for entries in [
        vec![
            (1, key_value(&SECRET)),
            (2, binding_value(CHAIN, 0, 0)),
            (3, Vec::new()),
        ],
        vec![(1, key_value(&SECRET)), (3, vec![0])],
    ] {
        deterministic::Runner::default().start(|ctx| async move {
            write_raw(&ctx, &entries).await;
            assert!(matches!(
                Record::open(ctx.child("open")).await,
                Err(Error::Corrupt { .. })
            ));
        });
    }
}

#[test]
fn rotate_key_from_unbound() {
    deterministic::Runner::default().start(|ctx| async move {
        drop(Record::provision(ctx.child("provision")).await.unwrap());
        let mut record = Record::open(ctx.child("open")).await.unwrap();
        let old = record.stored_public().unwrap();
        let new = record.new_key(CHAIN).await.unwrap();
        assert_ne!(new, old);
        drop(record);
        // K5 removed UNBOUND with the old KEY, so the record opens bound.
        let record = Record::open(ctx.child("reopen")).await.unwrap();
        assert_eq!(read(&record), (true, false, Some(Binding::unvoted(CHAIN))));
    });
}

#[test]
fn start_on_a_lone_key_still_retires() {
    deterministic::Runner::default().start(|ctx| async move {
        write_raw(&ctx, &[(1, key_value(&SECRET))]).await;
        let mut record = Record::open(ctx.child("open")).await.unwrap();
        let decision = record.start(CHAIN, 0).await.unwrap();
        assert!(matches!(decision, Startup::Retired(Reason::Inconsistent)));
    });
}

/// What a restart finds: the record's state, or `None` for a missing record.
type Found = Option<(bool, bool, Option<Binding>)>;

/// K1's verdict after a restart: `Unbound`, `Vote` with the exported key, or anything else.
#[derive(Debug, PartialEq)]
enum Verdict {
    Unbound,
    VotesWithExportedKey,
    Other,
    Missing,
}

/// Stops after `syncs` of provisioning's syncs (0, 1 or 2), or of the bind's (when `bind`).
/// Returns what a restart finds and K1's verdict on it.
fn stopped(syncs: usize, bind: bool) -> (Found, Verdict) {
    let (public, checkpoint) =
        deterministic::Runner::default().start_and_recover(|ctx| async move {
            if bind {
                let provisioned = Record::provision(ctx.child("provision")).await.unwrap();
                let public = provisioned.public_key().clone();
                provisioned.bind_syncs(CHAIN, syncs).await.unwrap();
                public
            } else {
                let provisioned = Record::provision_syncs(ctx.child("provision"), syncs)
                    .await
                    .unwrap();
                provisioned.public_key().clone()
            }
        });
    deterministic::Runner::from(checkpoint).start(|ctx| async move {
        match Record::open(ctx.child("reopen")).await {
            Ok(mut record) => {
                let found = Some(read(&record));
                assert_eq!(record.stored_public().unwrap(), public, "another key");
                let verdict = match record.start(CHAIN, 0).await.unwrap() {
                    Startup::Unbound => Verdict::Unbound,
                    Startup::Vote(key) if key.public_key() == public => {
                        Verdict::VotesWithExportedKey
                    }
                    _ => Verdict::Other,
                };
                (found, verdict)
            }
            Err(Error::Missing) => (None, Verdict::Missing),
            Err(e) => unreachable!("{e}"),
        }
    })
}

#[test]
fn provision_crash_at_each_sync() {
    // CW's init opens both copies; the first sync writes one, which then opens as the newer.
    let unbound = Some((true, true, None));
    assert_eq!(stopped(0, false), (None, Verdict::Missing));
    assert_eq!(stopped(1, false), (unbound, Verdict::Unbound));
    assert_eq!(stopped(2, false), (unbound, Verdict::Unbound));
}

#[test]
fn bind_crash_at_each_sync() {
    // Unbound or bound, never mixed; only bound votes, and with the exported key.
    let unbound = Some((true, true, None));
    let bound = Some((true, false, Some(Binding::unvoted(CHAIN))));
    assert_eq!(stopped(0, true), (unbound, Verdict::Unbound));
    assert_eq!(stopped(1, true), (bound, Verdict::VotesWithExportedKey));
    assert_eq!(stopped(2, true), (bound, Verdict::VotesWithExportedKey));
}

#[test]
fn provision_and_bind_survive_one_damaged_copy() {
    for bind in [false, true] {
        for copy in [b"left".as_slice(), b"right"] {
            deterministic::Runner::default().start(|ctx| async move {
                let provisioned = Record::provision(ctx.child("provision")).await.unwrap();
                let public = provisioned.public_key().clone();
                let expected = if bind {
                    provisioned.bind(CHAIN).await.unwrap();
                    (true, false, Some(Binding::unvoted(CHAIN)))
                } else {
                    drop(provisioned);
                    (true, true, None)
                };
                damage(&ctx, copy).await;
                let record = Record::open(ctx.child("reopen")).await.unwrap();
                assert_eq!(read(&record), expected, "bind {bind}, copy {copy:?}");
                assert_eq!(record.stored_public().unwrap(), public);
            });
        }
    }
}
