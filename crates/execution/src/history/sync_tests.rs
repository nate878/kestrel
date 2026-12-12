//! Tests for storage spec Y2: the history MMR synced from a peer's pins.

use super::{sync::*, tests::*, *};
use commonware_parallel::Sequential;
use commonware_runtime::{Blob as _, ReadOptions, Storage as _, Supervisor as _};
use commonware_utils::Probability;

/// A peer's history over blocks 0 … n − 1, pruned below `pruned`.
async fn peer(ctx: &Ctx, prefix: &str, n: u64, pruned: u64) -> Hist {
    let hist = append(open_at(ctx, "peer", prefix).await, 0, n).await;
    if pruned > 0 {
        hist.prune(pruned).await.unwrap()
    } else {
        hist
    }
}

fn target(hist: &Hist) -> Target {
    Target {
        height: hist.leaves(),
        history_root: hist.root().unwrap(),
    }
}

async fn sync(
    ctx: &Ctx,
    prefix: &str,
    target: Target,
    b: u64,
    pins: Vec<Digest>,
) -> Result<Hist, SyncFailure> {
    let digests = (b..target.height).map(block);
    History::sync(
        ctx.child("sync"),
        prefix,
        Sequential,
        target,
        b,
        pins,
        digests,
    )
    .await
}

/// Y2.1: at genesis the MMR is empty, with no pins; pins or another root are the peer's fault.
#[test]
fn history_sync_genesis_empty() {
    run(|ctx| async move {
        let empty = open_at(&ctx, "empty", "empty").await;
        let genesis = target(&empty);
        assert_eq!(genesis.height, 0);
        let synced = sync(&ctx, "synced", genesis, 0, vec![]).await.unwrap();
        assert_eq!(synced.leaves(), 0);
        assert_eq!(synced.root().unwrap(), genesis.history_root);
        // An earlier attempt's leaves are not kept.
        let peer = peer(&ctx, "peer", 8, 0).await;
        sync(&ctx, "leftover", target(&peer), 0, vec![])
            .await
            .unwrap();
        let synced = sync(&ctx, "leftover", genesis, 0, vec![]).await.unwrap();
        assert_eq!(synced.leaves(), 0);
        assert!(matches!(
            sync(&ctx, "pins", genesis, 0, vec![block(0)]).await,
            Err(SyncFailure::Peer(SyncReject::Pins))
        ));
        let wrong = Target {
            history_root: block(1),
            ..genesis
        };
        assert!(matches!(
            sync(&ctx, "root", wrong, 0, vec![]).await,
            Err(SyncFailure::Peer(SyncReject::Root))
        ));
    });
}

/// Y2.2–Y2.3: pins at b from a peer, pruned there or not, and the retained suffix's digests
/// give X's leaf count and root, and every leaf from b on has a proof (RT2).
#[test]
fn history_sync_appends_retained_suffix() {
    run(|ctx| async move {
        for (n, b, pruned) in [(40, 24, 24), (40, 24, 0), (40, 0, 0), (33, 32, 32)] {
            let case = format!("{n}-{b}-{pruned}");
            let peer = peer(&ctx, &format!("peer-{case}"), n, pruned).await;
            let x = target(&peer);
            let pins = peer.pins(b).await.unwrap();
            let synced = sync(&ctx, &format!("synced-{case}"), x, b, pins)
                .await
                .unwrap();
            assert_eq!(target(&synced), x);
            assert_eq!(synced.oldest(), b);
            for height in [b, n - 1] {
                let proof = synced.proof(n, height).await.unwrap();
                assert!(verifies(&proof, height, &x.history_root));
            }
        }
    });
}

/// Y2.3: a wrong pin, or a wrong number of them, drops the peer and is never corruption; the
/// MMR is discarded, so an honest peer's pins then sync into the same directory.
#[test]
fn history_sync_rejects_bad_pins() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let x = target(&peer);
        let pins = peer.pins(24).await.unwrap();
        assert!(pins.len() > 1);
        let mut wrong = pins.clone();
        wrong[0] = block(99);
        let short = pins[1..].to_vec();
        let mut long = pins.clone();
        long.push(block(99));
        for (bad, why) in [
            (wrong, SyncReject::Root),
            (short, SyncReject::Pins),
            (long, SyncReject::Pins),
        ] {
            let result = sync(&ctx, "synced", x, 24, bad).await;
            assert!(
                matches!(result, Err(SyncFailure::Peer(reject)) if reject == why),
                "{why:?}: {:?}",
                result.map(|h| h.leaves())
            );
        }
        let synced = sync(&ctx, "synced", x, 24, pins).await.unwrap();
        assert_eq!(target(&synced), x);
    });
}

/// Nothing an earlier attempt left is reused: the MMR is rebuilt from the pins each time, so
/// a held peak cannot hide a wrong pin of the right count, and another chain's leftovers do
/// not make an honest peer's pins fail.
#[test]
fn history_sync_never_reuses_earlier_leaves() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let x = target(&peer);
        let pins = peer.pins(24).await.unwrap();
        let first = sync(&ctx, "synced", x, 24, pins.clone()).await.unwrap();
        drop(first);
        // The pin for leaves 16 … 23 lies under the held 32-leaf peak.
        let mut wrong = pins.clone();
        let last = wrong.len() - 1;
        wrong[last] = block(99);
        let result = sync(&ctx, "synced", x, 24, wrong).await;
        assert!(
            matches!(result, Err(SyncFailure::Peer(SyncReject::Root))),
            "{:?}",
            result.map(|h| h.leaves())
        );
        let again = sync(&ctx, "synced", x, 24, pins.clone()).await.unwrap();
        assert_eq!(target(&again), x);
        let proof = again.proof(40, 24).await.unwrap();
        assert!(verifies(&proof, 24, &x.history_root));
        drop(again);

        // Another chain's MMR at the same b, left in the directory.
        let other = append(open_at(&ctx, "other", "other").await, 1_000, 1_032).await;
        let other_x = target(&other);
        let other_pins = other.pins(24).await.unwrap();
        let digests = (1_024..1_032).map(block);
        let left = History::sync(
            ctx.child("left"),
            "leftover",
            Sequential,
            other_x,
            24,
            other_pins,
            digests,
        )
        .await
        .unwrap();
        drop(left);
        let honest = sync(&ctx, "leftover", x, 24, pins).await.unwrap();
        assert_eq!(target(&honest), x);
    });
}

/// A local storage failure is the node's: it is not blamed on the peer.
#[test]
fn history_sync_local_error_is_not_the_peers() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let x = target(&peer);
        let pins = peer.pins(24).await.unwrap();
        ctx.storage_fault_config().write().sync_rate = Some(Probability::new(1, 1).unwrap());
        let result = sync(&ctx, "synced", x, 24, pins).await;
        *ctx.storage_fault_config().write() = Default::default();
        assert!(
            matches!(result, Err(SyncFailure::Local(_))),
            "{:?}",
            result.err()
        );
    });
}

fn always() -> Probability {
    Probability::new(1, 1).unwrap()
}

/// A sync stopped by a storage fault, after CW persisted its new boundary and the journal's
/// clear intent, does not keep a later sync, to genesis or to X, from starting fresh.
#[test]
fn history_sync_after_interrupted_sync() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let x = target(&peer);
        let pins = peer.pins(24).await.unwrap();
        for (n, to_genesis) in [false, true].into_iter().enumerate() {
            let prefix = format!("interrupted{n}");
            ctx.storage_fault_config().write().remove_rate = Some(always());
            let stopped = sync(&ctx, &prefix, x, 24, pins.clone()).await;
            *ctx.storage_fault_config().write() = Default::default();
            assert!(
                matches!(stopped, Err(SyncFailure::Local(_))),
                "{:?}",
                stopped.err()
            );
            if to_genesis {
                let empty = open_at(&ctx, "empty", "empty").await;
                let synced = sync(&ctx, &prefix, target(&empty), 0, vec![])
                    .await
                    .unwrap();
                assert_eq!(synced.leaves(), 0);
            } else {
                let synced = sync(&ctx, &prefix, x, 24, pins.clone()).await.unwrap();
                assert_eq!(target(&synced), x);
            }
        }
    });
}

/// A b or height outside CW's range, or b with pins at genesis, is the node's mistake: it is
/// refused before CW sees it, never a panic and never the peer's.
#[test]
fn history_sync_refuses_bad_bounds() {
    run(|ctx| async move {
        let huge = Target {
            height: u64::MAX,
            history_root: block(0),
        };
        let genesis = Target {
            height: 0,
            history_root: open_at(&ctx, "empty", "empty").await.root().unwrap(),
        };
        let peer = peer(&ctx, "peer", 2, 0).await;
        let one_pin = peer.pins(1).await.unwrap();
        let cases = [
            (huge, 0, vec![]),
            (huge, u64::MAX - 1, vec![]),
            (genesis, 1, one_pin),
            (target(&peer), 2, vec![]),
        ];
        for (n, (target, b, pins)) in cases.into_iter().enumerate() {
            let result = sync(&ctx, &format!("bounds{n}"), target, b, pins).await;
            assert!(
                matches!(result, Err(SyncFailure::Local(Error::SyncRange { .. }))),
                "case {n}: {:?}",
                result.map(|h| h.leaves())
            );
        }
    });
}

/// Exactly X.height − b digests are appended: fewer or more is the node's mistake, refused
/// without blaming the peer.
#[test]
fn history_sync_takes_exactly_the_suffix() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let x = target(&peer);
        let pins = peer.pins(24).await.unwrap();
        for (n, digests) in [
            (24..39).map(block).collect::<Vec<_>>(),
            (24..41).map(block).collect(),
        ]
        .into_iter()
        .enumerate()
        {
            let result = History::sync(
                ctx.child("sync"),
                &format!("suffix{n}"),
                Sequential,
                x,
                24,
                pins.clone(),
                digests,
            )
            .await;
            assert!(
                matches!(result, Err(SyncFailure::Local(Error::SyncDigests { .. }))),
                "case {n}: {:?}",
                result.map(|h| h.leaves())
            );
        }
    });
}

/// A durable boundary ahead of the journal, with no clear intent (an `init_sync` stopped
/// between the two), which plain `init` refuses, does not keep a later sync from starting
/// fresh. The state is built by giving 8 held leaves another sync's boundary at 24.
#[test]
fn history_sync_after_boundary_ahead_of_journal() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let x = target(&peer);
        let pins = peer.pins(24).await.unwrap();
        for (n, to_genesis) in [false, true].into_iter().enumerate() {
            let prefix = format!("ahead{n}");
            drop(append(open_at(&ctx, "held", &prefix).await, 0, 8).await);
            drop(
                sync(&ctx, &format!("donor{n}"), x, 24, pins.clone())
                    .await
                    .unwrap(),
            );
            for name in [b"left".as_slice(), b"right"] {
                let (from, len) = ctx
                    .open(&format!("donor{n}-history-pins"), name)
                    .await
                    .unwrap();
                let bytes = from
                    .read_at(0, usize::try_from(len).unwrap(), ReadOptions::default())
                    .await
                    .unwrap()
                    .coalesce();
                let (to, _) = ctx
                    .open(&format!("{prefix}-history-pins"), name)
                    .await
                    .unwrap();
                to.resize(0).await.unwrap();
                to.write_at(0, bytes.as_ref().to_vec(), Default::default())
                    .await
                    .unwrap();
                to.sync().await.unwrap();
            }
            let plain = History::init(ctx.child("plain"), &prefix, Sequential).await;
            assert!(
                matches!(
                    plain,
                    Err(Error::Merkle {
                        source: MerkleError::MissingNode(_),
                        ..
                    })
                ),
                "{:?}",
                plain.map(|h| h.leaves())
            );
            if to_genesis {
                let empty = open_at(&ctx, "empty", "empty").await;
                let synced = sync(&ctx, &prefix, target(&empty), 0, vec![])
                    .await
                    .unwrap();
                assert_eq!(synced.leaves(), 0);
                assert_eq!(synced.root().unwrap(), target(&empty).history_root);
            } else {
                let synced = sync(&ctx, &prefix, x, 24, pins.clone()).await.unwrap();
                assert_eq!(target(&synced), x);
            }
        }
    });
}

/// Yields its items in turn, `None`s included, so it can resume after ending.
struct Resuming(std::vec::IntoIter<Option<Digest>>);

impl Iterator for Resuming {
    type Item = Digest;
    fn next(&mut self) -> Option<Digest> {
        self.0.next().flatten()
    }
}

/// An iterator that ends one digest short and then resumes is short, not exact.
#[test]
fn history_sync_short_suffix_stays_short() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let mut items: Vec<_> = (24..39).map(|h| Some(block(h))).collect();
        items.extend([None, Some(block(39)), None]);
        let result = History::sync(
            ctx.child("sync"),
            "gappy",
            Sequential,
            target(&peer),
            24,
            peer.pins(24).await.unwrap(),
            Resuming(items.into_iter()),
        )
        .await;
        assert!(
            matches!(
                result,
                Err(SyncFailure::Local(Error::SyncDigests {
                    expected: 16,
                    got: 15
                }))
            ),
            "{:?}",
            result.map(|h| h.leaves())
        );
    });
}

/// Streamed in chunks, as the handover reads the archive (Y5), the suffix is still exact:
/// appending past it is the node's mistake, never blamed on the peer as a wrong root.
#[test]
fn history_sync_in_chunks_takes_exactly_the_suffix() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 40, 24).await;
        let x = target(&peer);
        let pins = peer.pins(24).await.unwrap();
        let start = |prefix: &'static str| {
            History::sync_from(ctx.child("sync"), prefix, Sequential, x, 24, pins.clone())
        };
        let mut sync = start("chunks").await.unwrap();
        for chunk in (24..40).map(block).collect::<Vec<_>>().chunks(5) {
            sync = sync.append(chunk).await.unwrap();
        }
        assert_eq!(target(&sync.finish().await.unwrap()), x);
        let sync = start("over").await.unwrap();
        let over: Vec<_> = (24..41).map(block).collect();
        assert!(matches!(
            sync.append(&over).await,
            Err(Error::SyncDigests {
                expected: 16,
                got: 17
            })
        ));
    });
}

/// One slice longer than an MMR batch is applied in batches of at most 4,096, all of it.
#[test]
fn history_sync_long_slice_is_applied_whole() {
    run(|ctx| async move {
        let peer = peer(&ctx, "peer", 4_100, 0).await;
        let x = target(&peer);
        let sync = History::sync_from(ctx.child("sync"), "long", Sequential, x, 0, Vec::new())
            .await
            .unwrap();
        let digests: Vec<_> = (0..4_100).map(block).collect();
        let sync = sync.append(&digests).await.unwrap();
        assert_eq!(target(&sync.finish().await.unwrap()), x);
    });
}
