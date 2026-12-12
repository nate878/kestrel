//! Y5 under faults: a state from another directory, torn writes inside each step, and an
//! earlier attempt's WAL sections.

use super::{
    disk::Wal,
    handover::Step,
    handover_tests::{
        B, X, assert_handed_over, backfill_all, chain, hand_over, peer_state, responses_for,
        sync_state,
    },
    tests::*,
    *,
};
use crate::state::{
    self,
    sync_fixtures::{TestState, honest},
};
use commonware_runtime::{
    Blob as _, Runner as _, Storage as _, Supervisor as _,
    deterministic::{self, FaultConfig, PartialWriteMode, WriteConfig},
};
use commonware_utils::probability;

async fn refuses_to_open(ctx: &Ctx) {
    let opened = TestStore::open(ctx.child("open"), &layout("node"), &BTreeMap::new()).await;
    assert!(
        matches!(opened, Err(Error::State(state::Error::ConfigIdMissing))),
        "{:?}",
        opened.err()
    );
}

/// A state synced under another prefix, or a layout other than the handover's, is refused
/// before anything is written: the ID never stamps a directory whose state is elsewhere.
#[test]
fn handover_refuses_a_state_from_elsewhere() {
    run(|ctx| async move {
        let chain = chain(&ctx, "elsewhere", false).await;
        let l = layout("node");
        let x = header(&chain.blocks[X as usize]);
        let pins = chain.peer.history().pins(B).await.unwrap();
        let (peer, root) = honest(peer_state(&ctx, &chain, X, "a").await);
        let (foreign, _) = TestState::sync(ctx.child("sync"), &layout("other"), &root, [peer])
            .await
            .unwrap();
        let handover = Handover::begin(ctx.child("first"), &l, x, B).await.unwrap();
        let handover = backfill_all(&chain, handover).await;
        let finished = handover.finish(&l, foreign, pins.clone()).await;
        assert!(
            matches!(
                finished,
                Err(Error::Handover("the state is not this directory's"))
            ),
            "{:?}",
            finished.err()
        );
        refuses_to_open(&ctx).await;
        let state = sync_state(&ctx, &chain, X, "b").await;
        let handover = Handover::begin(ctx.child("second"), &l, x, B)
            .await
            .unwrap();
        let handover = backfill_all(&chain, handover).await;
        let finished = handover.finish(&layout("other"), state, pins).await;
        assert!(
            matches!(
                finished,
                Err(Error::Handover("the layout is not the handover's"))
            ),
            "{:?}",
            finished.err()
        );
        refuses_to_open(&ctx).await;
        let (store, _) = hand_over(&ctx, &chain, X, B, None, "c").await.unwrap();
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
}

/// Every sync fails from here on, and unsynced writes survive only as a random prefix.
fn torn_config(f: &mut FaultConfig) {
    f.sync_rate = Some(probability!(1.0));
    f.write_rate = Some(WriteConfig {
        failure_rate: probability!(0.0),
        retention_rate: probability!(0.5),
        mode: PartialWriteMode::Prefix,
    });
}

fn tear_writes(ctx: &Ctx) {
    torn_config(&mut ctx.storage_fault_config().write());
}

/// Where the writes tear: resetting an earlier attempt's archive, a second backfill response
/// (across an archive section), the history sync, or inside a step of `finish`.
#[derive(Clone, Copy, Debug)]
enum Tear {
    Begin,
    Response,
    History,
    After(Step),
}

const TEARS: [Tear; 7] = [
    Tear::Begin,
    Tear::Response,
    Tear::History,
    Tear::After(Step::History),
    Tear::After(Step::Leaf),
    Tear::After(Step::Wal),
    Tear::After(Step::Boundary),
];

/// The storage a sync failure at `tear` leaves, with torn writes. The failure is the node's
/// storage error, never corruption.
fn torn(tear: Tear) -> deterministic::Checkpoint {
    let (_, checkpoint) =
        deterministic::Runner::default().start_and_recover(move |ctx| async move {
            let chain = chain(&ctx, "torn1", false).await;
            let l = layout("node");
            let x = header(&chain.blocks[X as usize]);
            let failed = async {
                if matches!(tear, Tear::Begin) {
                    let stopped = hand_over(&ctx, &chain, X + 1, B, Some(Step::Wal), "a").await;
                    assert!(matches!(stopped, Err(Error::HandoverStopped(Step::Wal))));
                    tear_writes(&ctx);
                    Handover::begin(ctx.child("handover"), &l, x, B).await?;
                    return Ok(());
                }
                let state = sync_state(&ctx, &chain, X, "a").await;
                let mut handover = Handover::begin(ctx.child("handover"), &l, x, B).await?;
                if let Tear::After(step) = tear {
                    let faults = ctx.storage_fault_config();
                    handover.fault =
                        Some((step, Box::new(move || torn_config(&mut faults.write()))));
                }
                let mut first = true;
                while let Some(next) = handover.next() {
                    if matches!(tear, Tear::Response) && !first {
                        tear_writes(&ctx);
                    }
                    first = false;
                    let mut blocks = Vec::new();
                    for height in (next.saturating_sub(3).max(B)..=next).rev() {
                        blocks.push(chain.peer.retained(height).await.unwrap().unwrap());
                    }
                    let Backfilled::Accepted(h) = handover.backfill(blocks).await? else {
                        unreachable!("an honest response was refused");
                    };
                    handover = h;
                }
                if matches!(tear, Tear::History) {
                    tear_writes(&ctx);
                }
                let pins = chain.peer.history().pins(B).await.unwrap();
                handover.finish(&l, state, pins).await?;
                Ok::<(), Error>(())
            }
            .await;
            let failed = failed.expect_err("no sync failed");
            assert!(!matches!(failed, Error::Corrupt(_)), "{tear:?}: {failed}");
        });
    checkpoint
}

#[test]
fn handover_torn_writes_restart() {
    for tear in TEARS {
        deterministic::Runner::from(torn(tear)).start(move |ctx| async move {
            *ctx.storage_fault_config().write() = FaultConfig::default();
            let chain = chain(&ctx, "torn2", false).await;
            refuses_to_open(&ctx).await;
            let (store, _) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
            assert_handed_over(&ctx, store, &chain, X, B).await;
        });
    }
}

/// An earlier attempt's WAL is removed unread: a section with no frame, as a crash after CW
/// created the section but before the frame was written leaves it, and a complete frame that
/// does not decode. The handover never reads the WAL it replaces, so neither stops a retry.
#[test]
fn handover_replaces_the_whole_wal() {
    run(|ctx| async move {
        let chain = chain(&ctx, "wal", false).await;
        let (wal, _) = Wal::init(ctx.child("wal"), "node", u64::MAX, u64::MAX)
            .await
            .unwrap();
        drop(
            wal.append_raw(X + 3, 7, chain.blocks[X as usize + 3].clone())
                .await
                .unwrap(),
        );
        let (blob, _) = ctx.open("node-wal", &(X + 5).to_be_bytes()).await.unwrap();
        blob.sync().await.unwrap();
        drop(blob);
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "a").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_eq!(
            ctx.scan("node-wal").await.unwrap(),
            vec![X.to_be_bytes().to_vec()]
        );
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
}
