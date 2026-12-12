//! Y5: the handover from synced stores to a normal store, with a crash after every step; Y4: a
//! young chain needs no data honest peers may prune.

use super::{
    disk::{BoundaryStore, Wal},
    handover::Step,
    tests::*,
    *,
};
use crate::state::{
    self, scheme1,
    sync_fixtures::{TestState, big_block, honest, offer_of},
};
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

/// X's height, the retention boundary b, and the blocks per backfill response.
const X: u64 = 12;
const B: u64 = 5;
const BATCH: u64 = 3;

/// A chain two blocks past X, so blocks X + 1 and X + 2 can follow the handover, and a peer
/// holding it all. `big` blocks move QMDB's floor, so a pruned peer's state starts past 0.
struct Chain {
    label: &'static str,
    blocks: Vec<Block>,
    peer: TestStore,
    big: bool,
}

async fn chain(ctx: &Ctx, label: &'static str, big: bool) -> Chain {
    let specs = (0..=X + 2)
        .map(|n| {
            let mut spec = Spec::seeded(n.saturating_sub(1) as usize, n);
            if big && n > 0 {
                spec.changes = big_block(n, false);
            }
            spec
        })
        .collect();
    let blocks = build_custom(ctx, label, specs).await;
    let peer = TestStore::create(
        ctx.child("peer"),
        &layout(&format!("{label}-peer")),
        blocks[0].clone(),
    )
    .await
    .unwrap();
    let peer = extend(peer, &blocks[1..]).await;
    Chain {
        label,
        blocks,
        peer,
        big,
    }
}

/// A peer's state at height `x`, pruned as far as QMDB allows if `big`.
async fn peer_state(ctx: &Ctx, chain: &Chain, x: u64, attempt: &str) -> TestState {
    let prefix = format!("{}-state-{attempt}", chain.label);
    let mut state = TestState::create(
        ctx.child("peer_state"),
        &layout(&prefix),
        &chain.blocks[0].changes,
    )
    .await
    .unwrap();
    for block in &chain.blocks[1..=x as usize] {
        let batch = state.stage(None, &block.changes).await.unwrap();
        state = state.apply(batch).await.unwrap();
    }
    if chain.big {
        state = state.prune().await.unwrap();
    }
    state
}

/// Y1 into the node's directory, from an honest peer at `x`.
async fn sync_state(ctx: &Ctx, chain: &Chain, x: u64, attempt: &str) -> TestState {
    let (peer, root) = honest(peer_state(ctx, chain, x, attempt).await);
    assert_eq!(root, header(&chain.blocks[x as usize]).state_root);
    let (state, dropped) = TestState::sync(ctx.child("sync"), &layout("node"), &root, [peer])
        .await
        .unwrap();
    assert!(dropped.is_empty());
    state
}

fn responses_for(x: u64, b: u64) -> usize {
    (x - b + 1).div_ceil(BATCH) as usize
}

/// The handover to X = `x` with boundary `b`, from honest peers, stopping after `stop`.
/// Returns the store and how many backfill responses it asked for.
async fn hand_over(
    ctx: &Ctx,
    chain: &Chain,
    x: u64,
    b: u64,
    stop: Option<Step>,
    attempt: &str,
) -> Result<(TestStore, usize), Error> {
    let l = layout("node");
    let state = sync_state(ctx, chain, x, attempt).await;
    let mut handover = Handover::begin(
        ctx.child("handover"),
        &l,
        header(&chain.blocks[x as usize]),
        b,
    )
    .await?;
    handover.stop = stop;
    let mut responses = 0;
    while let Some(next) = handover.next() {
        let mut blocks = Vec::new();
        for height in (next.saturating_sub(BATCH - 1).max(b)..=next).rev() {
            blocks.push(chain.peer.retained(height).await.unwrap().unwrap());
        }
        responses += 1;
        let Backfilled::Accepted(accepted) = handover.backfill(blocks).await? else {
            unreachable!("an honest response was refused");
        };
        handover = accepted;
    }
    let pins = chain.peer.history().pins(b).await.unwrap();
    let Finished::Open(store) = handover.finish(&l, state, pins).await? else {
        unreachable!("an honest peer's pins were refused");
    };
    Ok((store, responses))
}

/// The store is at X = `x` of `chain`, holding blocks b … x; blocks x + 1 and x + 2 then
/// commit through G1–G3, and the store reopens through G4 after each.
async fn assert_handed_over(ctx: &Ctx, store: TestStore, chain: &Chain, x: u64, b: u64) {
    let at = |store: &TestStore, h: u64| {
        let block = &chain.blocks[h as usize];
        assert_eq!(store.published().tip().header, header(block));
        assert_eq!(scheme1(&store.state().root()), header(block).state_root);
        assert_eq!(store.history().leaves(), h + 1);
        assert_eq!(
            store.history().root().unwrap(),
            header(&chain.blocks[h as usize + 1]).history_root
        );
    };
    at(&store, x);
    assert_eq!(store.retained_from(), Some(b));
    for height in b..=x {
        assert_eq!(
            store.retained(height).await.unwrap(),
            chain.peer.retained(height).await.unwrap()
        );
    }
    let reopen = async |store: TestStore, n: usize| {
        drop(store);
        let (store, unresolved) = TestStore::open(
            ctx.child(["reopen0", "reopen1", "reopen2"][n]),
            &layout("node"),
            &BTreeMap::new(),
        )
        .await
        .unwrap();
        assert!(unresolved.is_empty());
        store
    };
    let mut store = reopen(store, 0).await;
    at(&store, x);
    for (n, height) in [x + 1, x + 2].into_iter().enumerate() {
        if height as usize + 1 >= chain.blocks.len() {
            break;
        }
        store = extend(store, &chain.blocks[height as usize..=height as usize]).await;
        store = reopen(store, n + 1).await;
        at(&store, height);
    }
}

#[test]
fn handover_opens_at_x() {
    run(|ctx| async move {
        let chain = chain(&ctx, "opens", false).await;
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "a").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
}

/// Where a crash test stops: after the state sync, or after a handover step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Crash {
    State,
    At(Step),
}

const CRASHES: [Crash; 7] = [
    Crash::State,
    Crash::At(Step::Backfilled),
    Crash::At(Step::History),
    Crash::At(Step::Leaf),
    Crash::At(Step::Wal),
    Crash::At(Step::Boundary),
    Crash::At(Step::Id),
];

/// The storage a crash at `crash` leaves: unsynced writes are lost.
fn crashed(crash: Crash) -> deterministic::Checkpoint {
    let (_, checkpoint) = deterministic::Runner::default().start_and_recover(|ctx| async move {
        let chain = chain(&ctx, "crash1", false).await;
        match crash {
            Crash::State => drop(sync_state(&ctx, &chain, X, "a").await),
            Crash::At(step) => {
                let stopped = hand_over(&ctx, &chain, X, B, Some(step), "a").await;
                assert!(
                    matches!(stopped, Err(Error::HandoverStopped(s)) if s == step),
                    "{crash:?}: {:?}",
                    stopped.err()
                );
            }
        }
    });
    checkpoint
}

#[test]
fn handover_crash_at_each_step() {
    for crash in CRASHES {
        deterministic::Runner::from(crashed(crash)).start(|ctx| async move {
            let chain = chain(&ctx, "crash2", false).await;
            let opened =
                TestStore::open(ctx.child("open"), &layout("node"), &BTreeMap::new()).await;
            let store = if crash == Crash::At(Step::Id) {
                let (store, _) = opened.unwrap();
                let again = Handover::begin(
                    ctx.child("again"),
                    &layout("node"),
                    header(&chain.blocks[X as usize]),
                    B,
                )
                .await;
                assert!(matches!(
                    again,
                    Err(Error::State(state::Error::ConfigIdExists { .. }))
                ));
                store
            } else {
                // No configuration ID: the directory refuses to open, and the handover is redone.
                assert!(
                    matches!(opened, Err(Error::State(state::Error::ConfigIdMissing))),
                    "{crash:?}: {:?}",
                    opened.err()
                );
                let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
                // The archive's held run is resumed, not fetched again.
                let expected = match crash {
                    Crash::State => responses_for(X, B),
                    Crash::At(Step::Backfilled) => responses_for(X, B) - 1,
                    Crash::At(_) => 0,
                };
                assert_eq!(responses, expected, "{crash:?}");
                store
            };
            assert_handed_over(&ctx, store, &chain, X, B).await;
        });
    }
}

/// A held run for another X, or another b, is destroyed and backfilled again: a run above the
/// new X would otherwise put a block above the boundary.
#[test]
fn handover_restarts_with_another_x() {
    run(|ctx| async move {
        let chain = chain(&ctx, "another", false).await;
        for (n, (x, b)) in [(X + 1, B), (X, B + 1)].into_iter().enumerate() {
            let l = layout("node");
            let first =
                Handover::begin(ctx.child("first"), &l, header(&chain.blocks[x as usize]), b)
                    .await
                    .unwrap();
            let blocks = vec![chain.peer.retained(x).await.unwrap().unwrap()];
            let Backfilled::Accepted(first) = first.backfill(blocks).await.unwrap() else {
                unreachable!("an honest response was refused");
            };
            drop(first);
            if n == 1 {
                let (store, responses) = hand_over(&ctx, &chain, X, B, None, &format!("again{n}"))
                    .await
                    .unwrap();
                assert_eq!(responses, responses_for(X, B));
                assert_handed_over(&ctx, store, &chain, X, B).await;
            }
        }
    });
}

#[test]
fn handover_refuses_a_directory_that_opens() {
    run(|ctx| async move {
        let chain = chain(&ctx, "refuses", false).await;
        let store = TestStore::create(
            ctx.child("create"),
            &layout("node"),
            chain.blocks[0].clone(),
        )
        .await
        .unwrap();
        drop(store);
        let begun = Handover::begin(
            ctx.child("handover"),
            &layout("node"),
            header(&chain.blocks[X as usize]),
            B,
        )
        .await;
        assert!(matches!(
            begun,
            Err(Error::State(state::Error::ConfigIdExists { .. }))
        ));
    });
}

/// A store committed through X − 1 under `prefix`, closed.
async fn store_below_x(ctx: &Ctx, chain: &Chain, prefix: &str) {
    let store = TestStore::create(
        ctx.child("create"),
        &layout(prefix),
        chain.blocks[0].clone(),
    )
    .await
    .unwrap();
    drop(extend(store, &chain.blocks[1..X as usize]).await);
}

fn retained(block: &Block) -> Retained {
    Retained {
        header: block.header.clone(),
        receipts: block.receipts.clone(),
    }
}

async fn opens_corrupt(ctx: &Ctx, prefix: &str, what: &str) {
    let opened = TestStore::open(ctx.child("open"), &layout(prefix), &BTreeMap::new()).await;
    assert!(
        matches!(&opened, Err(Error::Corrupt(m)) if m.contains(what)),
        "{prefix}: {:?}",
        opened.err()
    );
}

/// A synced boundary entry at h whose state is not at r_h is corrupt: its (empty) changes are
/// never re-applied, even with the parent's state and WAL entry at hand.
#[test]
fn synced_entry_never_reapplied() {
    run(|ctx| async move {
        let chain = chain(&ctx, "reapply", false).await;
        store_below_x(&ctx, &chain, "node").await;
        let x = &chain.blocks[X as usize];
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX, u64::MAX)
            .await
            .unwrap()
            .0;
        drop(wal.append_synced(X, retained(x)).await.unwrap());
        let r_x = peer_state(&ctx, &chain, X, "r").await.root();
        let boundary = BoundaryStore::init(ctx.child("boundary"), "node")
            .await
            .unwrap();
        drop(
            boundary
                .put(Boundary {
                    height: X,
                    digest: digest(x),
                    state_root: r_x,
                    history_leaves: X + 1,
                    history_root: header(&chain.blocks[X as usize + 1]).history_root,
                })
                .await
                .unwrap(),
        );
        opens_corrupt(&ctx, "node", "synced boundary entry").await;
    });
}

/// A synced boundary entry above the boundary is corrupt: it is never executed.
#[test]
fn synced_entry_above_boundary_is_corrupt() {
    run(|ctx| async move {
        let chain = chain(&ctx, "above", false).await;
        store_below_x(&ctx, &chain, "node").await;
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX, u64::MAX)
            .await
            .unwrap()
            .0;
        drop(
            wal.append_synced(X, retained(&chain.blocks[X as usize]))
                .await
                .unwrap(),
        );
        opens_corrupt(&ctx, "node", "synced boundary entry").await;
    });
}

/// A WAL entry of an unknown kind, or a synced entry with changes, is a malformed frame.
#[test]
fn wal_entry_kinds_decode_strictly() {
    run(|ctx| async move {
        let chain = chain(&ctx, "kinds", false).await;
        let x = &chain.blocks[X as usize];
        for (prefix, kind, block) in [
            ("unknown", 2, x.clone()),
            ("changes", 1, x.clone()),
            ("executed", 0, x.clone()),
        ] {
            store_below_x(&ctx, &chain, prefix).await;
            let wal = Wal::init(ctx.child("wal"), prefix, u64::MAX, u64::MAX)
                .await
                .unwrap()
                .0;
            drop(wal.append_raw(X, kind, block).await.unwrap());
            if kind == 0 {
                // The control: an executed block above the boundary replays.
                let (store, _) =
                    TestStore::open(ctx.child("open"), &layout(prefix), &BTreeMap::new())
                        .await
                        .unwrap();
                assert_eq!(store.pending_blocks(), vec![(X, digest(x))]);
            } else {
                opens_corrupt(&ctx, prefix, "kind").await;
            }
        }
    });
}

/// Y4: a chain younger than the window hands over with b = 0, no pins, and a peer whose state
/// is pruned, so the sync starts past 0.
#[test]
fn young_chain_sync_does_not_need_pruned_data() {
    run(|ctx| async move {
        let chain = chain(&ctx, "young", true).await;
        let pruned = peer_state(&ctx, &chain, X, "probe").await;
        assert!(offer_of(&pruned).range.start > 0);
        assert!(chain.peer.history().pins(0).await.unwrap().is_empty());
        let (store, responses) = hand_over(&ctx, &chain, X, 0, None, "a").await.unwrap();
        assert_eq!(responses, responses_for(X, 0));
        assert_handed_over(&ctx, store, &chain, X, 0).await;
    });
}
