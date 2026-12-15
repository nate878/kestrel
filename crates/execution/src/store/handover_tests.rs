//! Y5: the handover from synced stores to a normal store, with a crash after every step; Y4: a
//! young chain needs no data honest peers may prune.

use super::{archive::BlockArchive, handover::Step, tests::*, *};
use crate::state::{
    self, Record, record_key, scheme1,
    sync_fixtures::{TestState, big_block, honest, offer_of},
};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Storage as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;

pub(super) type TestHandover = Handover<Ctx, EightCap, Sequential>;

/// X's height, the retention boundary b, and the blocks per backfill response.
pub(super) const X: u64 = 12;
pub(super) const B: u64 = 5;
const BATCH: u64 = 3;

/// A chain three blocks past X, so blocks X + 1 and X + 2 can follow the handover, and a peer
/// holding it all. `big` blocks move QMDB's floor, so a pruned peer's state starts past 0.
pub(super) struct Chain {
    label: &'static str,
    pub(super) blocks: Vec<Block>,
    pub(super) peer: TestStore,
    big: bool,
}

pub(super) async fn chain(ctx: &Ctx, label: &'static str, big: bool) -> Chain {
    let specs = (0..=X + 3)
        .map(|n| {
            let mut spec = Spec::seeded(n.saturating_sub(1) as usize, n);
            if big && n > 0 {
                // The generic State fixture's keys are account hashes here: tag them (A2).
                spec.changes = big_block(n, false)
                    .into_iter()
                    .map(|(account, value)| (record_key(Record::Balance, &account), value))
                    .collect();
            }
            spec
        })
        .collect();
    let blocks = build_custom(ctx, label, specs).await;
    let peer = TestStore::create_executed(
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
pub(super) async fn peer_state(ctx: &Ctx, chain: &Chain, x: u64, attempt: &str) -> TestState {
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

/// Y5 step 1: the handover syncs its state from an honest peer at `x`.
pub(super) async fn sync_state(
    ctx: &Ctx,
    chain: &Chain,
    x: u64,
    handover: &mut TestHandover,
    attempt: &str,
) {
    let (peer, root) = honest(peer_state(ctx, chain, x, attempt).await).await;
    assert_eq!(root, header(&chain.blocks[x as usize]).state_root);
    handover.sync_state(peer).await.unwrap();
}

pub(super) fn responses_for(x: u64, b: u64) -> usize {
    (x - b + 1).div_ceil(BATCH) as usize
}

/// The handover to X = `x` with boundary `b`, from honest peers, stopping after `stop`.
/// Returns the store and how many backfill responses it asked for.
pub(super) async fn hand_over(
    ctx: &Ctx,
    chain: &Chain,
    x: u64,
    b: u64,
    stop: Option<Step>,
    attempt: &str,
) -> Result<(TestStore, usize), Error> {
    let mut handover = Handover::begin(
        ctx.child("handover"),
        &layout("node"),
        header(&chain.blocks[x as usize]),
        b,
        Kept::for_tests(4),
    )
    .await?;
    sync_state(ctx, chain, x, &mut handover, attempt).await;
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
    let x_final = finalization(&digest(&chain.blocks[x as usize]));
    let Finished::Open(store) = handover.finish(pins, x_final).await? else {
        unreachable!("an honest peer's pins were refused");
    };
    Ok((store, responses))
}

/// The store is at X = `x` of `chain`, holding blocks b … x; blocks x + 1 and x + 2 then
/// commit through G1–G3, and the store reopens through G4 after each.
pub(super) async fn assert_handed_over(ctx: &Ctx, store: TestStore, chain: &Chain, x: u64, b: u64) {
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
    // AP6: while the WAL holds X's synced entry, the store gives its finalization.
    let x_final = finalization(&digest(&chain.blocks[x as usize]));
    assert_eq!(store.synced_finalization(), Some(x_final.as_slice()));
    assert_eq!(store.retained_from(), Some(b));
    for height in b..=x {
        assert_eq!(
            store.retained(height).await.unwrap(),
            chain.peer.retained(height).await.unwrap()
        );
    }
    let reopen = async |store: TestStore, n: usize| {
        drop(store);
        TestStore::open(
            ctx.child(["reopen0", "reopen1", "reopen2"][n]),
            &layout("node"),
        )
        .await
        .unwrap()
    };
    let mut store = reopen(store, 0).await;
    at(&store, x);
    assert_eq!(store.synced_finalization(), Some(x_final.as_slice()));
    // G5: each block of the acknowledgement window at X delivered again is a committed block,
    // answered from the archive without executing anything.
    for height in x.saturating_sub(MAX_PENDING_ACKS)..=x {
        let (s, verdict) = store
            .deliver_executed(chain.blocks[height as usize].clone())
            .await
            .unwrap();
        store = s;
        assert!(verdict.is_ok(), "{height}");
    }
    at(&store, x);
    for (n, height) in [x + 1, x + 2].into_iter().enumerate() {
        store = extend(store, &chain.blocks[height as usize..=height as usize]).await;
        store = reopen(store, n + 1).await;
        at(&store, height);
        if height == x + 1 {
            // X's synced entry is the boundary's parent now.
            assert_eq!(store.synced_finalization(), Some(x_final.as_slice()));
        }
    }
    // G2 step 5 pruned X's synced entry once X + 2 committed.
    assert_eq!(store.wal.oldest(), Some(x + 1));
    assert_eq!(store.synced_finalization(), None);
}

/// Y5 step 4: `finish` refuses a finalization that does not name X, or one over
/// `FINALIZATION_MAX`, before it writes anything.
#[test]
fn finish_refuses_a_finalization_of_another_block() {
    run(|ctx| async move {
        let chain = chain(&ctx, "final", false).await;
        let l = layout("node");
        let x = header(&chain.blocks[X as usize]);
        let pins = chain.peer.history().pins(B).await.unwrap();
        let mut oversized = finalization(&x.digest);
        oversized.resize(FINALIZATION_MAX + 1, 0);
        for (attempt, wrong) in [
            (
                "other",
                finalization(&digest(&chain.blocks[X as usize - 1])),
            ),
            ("oversized", oversized),
            ("empty", Vec::new()),
        ] {
            let handover = Handover::begin(ctx.child(attempt), &l, x, B, Kept::for_tests(4))
                .await
                .unwrap();
            let mut handover = backfill_all(&chain, handover).await;
            sync_state(&ctx, &chain, X, &mut handover, attempt).await;
            let finished = handover.finish(pins.clone(), wrong).await;
            assert!(
                matches!(
                    finished,
                    Err(Error::Handover("the finalization does not name X"))
                ),
                "{attempt}"
            );
        }
        let opened = TestStore::open(ctx.child("open"), &l).await;
        assert!(matches!(
            opened,
            Err(Error::State(state::Error::ConfigIdMissing))
        ));
    });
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

/// Where a crash test stops: after the handover's state sync, or after a later step.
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
            Crash::State => {
                let x = header(&chain.blocks[X as usize]);
                let mut handover = Handover::begin(
                    ctx.child("handover"),
                    &layout("node"),
                    x,
                    B,
                    Kept::for_tests(4),
                )
                .await
                .unwrap();
                sync_state(&ctx, &chain, X, &mut handover, "a").await;
            }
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
            let opened = TestStore::open(ctx.child("open"), &layout("node")).await;
            let store = if crash == Crash::At(Step::Id) {
                let store = opened.unwrap();
                let again = Handover::begin(
                    ctx.child("again"),
                    &layout("node"),
                    header(&chain.blocks[X as usize]),
                    B,
                    Kept::for_tests(4),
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

/// What an earlier attempt left for another X, a lower b, or with a hole is not reused: the
/// archive, the WAL and the history are rebuilt, so no block above X or below its floor, and
/// no synced entry above X, survives.
#[test]
fn handover_restarts_with_another_x() {
    // A handover to X + 1 stopped after its WAL entry, then one to X.
    run(|ctx| async move {
        let chain = chain(&ctx, "another", false).await;
        let stopped = hand_over(&ctx, &chain, X + 1, B, Some(Step::Wal), "a").await;
        assert!(matches!(stopped, Err(Error::HandoverStopped(Step::Wal))));
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
    // A run for X with a lower b: its floor would leave a hole below b.
    run(|ctx| async move {
        let chain = chain(&ctx, "lower", false).await;
        let l = layout("node");
        let x = header(&chain.blocks[X as usize]);
        let first = Handover::begin(ctx.child("first"), &l, x, B - 1, Kept::for_tests(4))
            .await
            .unwrap();
        let blocks = vec![chain.peer.retained(X).await.unwrap().unwrap()];
        let Backfilled::Accepted(first) = first.backfill(blocks).await.unwrap() else {
            unreachable!("an honest response was refused");
        };
        drop(first);
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
    // A run for X and b with a hole, as torn writes across sections could leave.
    run(|ctx| async move {
        let chain = chain(&ctx, "hole", false).await;
        let id = Some(state::PINNED.id());
        state::State::<Ctx, EightCap, Sequential>::set_staging(ctx.child("mark"), "node", id).await;
        let archive = BlockArchive::init(ctx.child("archive"), "node")
            .await
            .unwrap();
        let archive = archive.set_floor(B).await.unwrap();
        let mut held = Vec::new();
        for height in [X, X - 2] {
            let block = chain.peer.retained(height).await.unwrap().unwrap();
            held.push((height, digest(&chain.blocks[height as usize]), block));
        }
        drop(archive.put_all(held).await.unwrap());
        let (store, responses) = hand_over(&ctx, &chain, X, B, None, "b").await.unwrap();
        assert_eq!(responses, responses_for(X, B));
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
}

/// Backfills the whole run one block per response.
pub(super) async fn backfill_all(chain: &Chain, mut handover: TestHandover) -> TestHandover {
    while let Some(next) = handover.next() {
        let block = chain.peer.retained(next).await.unwrap().unwrap();
        let Backfilled::Accepted(h) = handover.backfill(vec![block]).await.unwrap() else {
            unreachable!("an honest response was refused");
        };
        handover = h;
    }
    handover
}

/// The node's own mistakes are refused before anything is written, never blamed on a peer: b
/// inside R3's kept window at X (Y2; here a test's 4 heights), and finishing before the state is synced or the backfill complete. The handover
/// syncs its state to X's root only: a peer at another height is dropped, and it is still not
/// synced. The state is never passed in, so no state from elsewhere can reach `finish`.
#[test]
fn handover_refuses_steps_out_of_order() {
    run(|ctx| async move {
        let chain = chain(&ctx, "order", false).await;
        let l = layout("node");
        let x = header(&chain.blocks[X as usize]);
        for b in [X - MAX_PENDING_ACKS + 1, X, X + 1] {
            let above = Handover::begin(ctx.child("above"), &l, x, b, Kept::for_tests(4)).await;
            assert!(
                matches!(
                    above,
                    Err(Error::Handover("b is inside R3's kept window at X"))
                ),
                "b {b}"
            );
        }
        let pins = chain.peer.history().pins(B).await.unwrap();
        let mut early = Handover::begin(ctx.child("early"), &l, x, B, Kept::for_tests(4))
            .await
            .unwrap();
        sync_state(&ctx, &chain, X, &mut early, "a").await;
        let finished = early.finish(pins.clone(), finalization(&x.digest)).await;
        assert!(matches!(
            finished,
            Err(Error::Handover("the backfill is not complete"))
        ));
        let handover = Handover::begin(ctx.child("unsynced"), &l, x, B, Kept::for_tests(4))
            .await
            .unwrap();
        let mut handover = backfill_all(&chain, handover).await;
        let (behind, _) = honest(peer_state(&ctx, &chain, X - 1, "behind").await).await;
        let synced = handover.sync_state(behind).await;
        assert!(
            matches!(
                &synced,
                Err(state::SyncError::Refused(state::Reject::RootNotInHeader))
            ),
            "{synced:?}"
        );
        let finished = handover.finish(pins, finalization(&x.digest)).await;
        assert!(matches!(
            finished,
            Err(Error::Handover("the state is not synced"))
        ));
        let opened = TestStore::open(ctx.child("open"), &l).await;
        assert!(matches!(
            opened,
            Err(Error::State(state::Error::ConfigIdMissing))
        ));
    });
}

/// Y5 step 8: b must keep the span X.height − b + 1 within `SPAN_MAX`. A larger span is the
/// node's mistake, refused before anything is written; exactly `SPAN_MAX` begins.
#[test]
fn handover_refuses_a_span_over_the_cap() {
    run(|ctx| async move {
        let l = layout("node");
        let at = |height: u64| {
            let zero = Digest::from([0; 32]);
            let bytes = header_bytes(height, &zero, (&zero, &zero, &zero), HEADER_PREFIX);
            Header::decode(&bytes).unwrap()
        };
        for (height, b) in [(SPAN_MAX, 0), (SPAN_MAX + 6, 5)] {
            let over =
                Handover::begin(ctx.child("over"), &l, at(height), b, Kept::for_tests(4)).await;
            assert!(
                matches!(over, Err(Error::Handover("the span is over SPAN_MAX"))),
                "{:?}",
                over.err()
            );
            // Nothing written: listing opens nothing.
            let floor = ctx.scan("node-archive-floor").await.unwrap_or_default();
            assert!(floor.is_empty());
        }
        let at_cap = Handover::begin(
            ctx.child("cap"),
            &l,
            at(SPAN_MAX + 4),
            5,
            Kept::for_tests(4),
        )
        .await
        .unwrap();
        assert_eq!(at_cap.next(), Some(SPAN_MAX + 4));
    });
}

/// Y2: under V2's window, b at X less 12,000 begins and one height more is refused before
/// anything is written (storage R3); near genesis only b = 0 begins.
#[test]
fn handover_keeps_v2_window() {
    run(|ctx| async move {
        let l = layout("node");
        let zero = Digest::from([0; 32]);
        let bytes = header_bytes(20_000, &zero, (&zero, &zero, &zero), HEADER_PREFIX);
        let x = Header::decode(&bytes).unwrap();
        let shallow = Handover::begin(ctx.child("shallow"), &l, x, 8_001, Kept::V2).await;
        assert!(
            matches!(shallow, Err(Error::Handover(_))),
            "{:?}",
            shallow.err()
        );
        let floor = ctx.scan("node-archive-floor").await.unwrap_or_default();
        assert!(floor.is_empty());
        let deep = Handover::begin(ctx.child("deep"), &l, x, 8_000, Kept::V2).await;
        let deep = deep.unwrap();
        assert_eq!(deep.next(), Some(20_000));
        drop(deep);
        // Near genesis, only b = 0 keeps the window.
        let bytes = header_bytes(100, &zero, (&zero, &zero, &zero), HEADER_PREFIX);
        let near = Header::decode(&bytes).unwrap();
        let l = layout("near");
        let one = Handover::begin(ctx.child("one"), &l, near, 1, Kept::V2).await;
        assert!(matches!(one, Err(Error::Handover(_))), "{:?}", one.err());
        let zero_b = Handover::begin(ctx.child("zero"), &l, near, 0, Kept::V2).await;
        assert_eq!(zero_b.unwrap().next(), Some(100));
    });
}

/// A refused backfill response writes nothing and keeps the handover; refused pins keep the
/// handover and its synced state. Both peers are dropped, and honest ones finish it.
#[test]
fn handover_drops_bad_peers_and_goes_on() {
    run(|ctx| async move {
        let chain = chain(&ctx, "bad", false).await;
        let l = layout("node");
        let x = header(&chain.blocks[X as usize]);
        let handover = Handover::begin(ctx.child("handover"), &l, x, B, Kept::for_tests(4))
            .await
            .unwrap();
        let skipped = vec![chain.peer.retained(X - 1).await.unwrap().unwrap()];
        let handover = match handover.backfill(skipped).await.unwrap() {
            Backfilled::Refused(h, reject) => {
                assert_eq!(reject, BackfillReject::Chain { height: X });
                h
            }
            Backfilled::Accepted(_) => unreachable!("a block off the chain was accepted"),
        };
        assert_eq!(handover.next(), Some(X));
        // A valid prefix with a bad tail is refused whole: nothing of it is written, so a
        // handover begun again still wants X.
        let mut tail = Vec::new();
        for height in [X, X - 2] {
            tail.push(chain.peer.retained(height).await.unwrap().unwrap());
        }
        let Backfilled::Refused(handover, reject) = handover.backfill(tail).await.unwrap() else {
            unreachable!("a response with a bad tail was accepted");
        };
        assert_eq!(reject, BackfillReject::Chain { height: X - 1 });
        drop(handover);
        let mut handover = Handover::begin(ctx.child("again"), &l, x, B, Kept::for_tests(4))
            .await
            .unwrap();
        assert_eq!(handover.next(), Some(X));
        sync_state(&ctx, &chain, X, &mut handover, "a").await;
        // Synced again, from another peer: the first state is closed before the second sync.
        sync_state(&ctx, &chain, X, &mut handover, "b").await;
        let handover = backfill_all(&chain, handover).await;
        let honest = chain.peer.history().pins(B).await.unwrap();
        let mut wrong = honest.clone();
        wrong[0] = digest(&chain.blocks[0]);
        let x_final = finalization(&x.digest);
        let handover = match handover.finish(wrong, x_final.clone()).await.unwrap() {
            Finished::Refused(handover, reject) => {
                assert_eq!(reject, crate::history::SyncReject::Root);
                handover
            }
            Finished::Open(_) => unreachable!("wrong pins were accepted"),
        };
        let Finished::Open(store) = handover.finish(honest, x_final).await.unwrap() else {
            unreachable!("an honest peer's pins were refused");
        };
        assert_handed_over(&ctx, store, &chain, X, B).await;
    });
}

#[test]
fn handover_refuses_a_directory_that_opens() {
    run(|ctx| async move {
        let chain = chain(&ctx, "refuses", false).await;
        let store = TestStore::create_executed(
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
            Kept::for_tests(4),
        )
        .await;
        assert!(matches!(
            begun,
            Err(Error::State(state::Error::ConfigIdExists { .. }))
        ));
    });
}

/// Y4: a chain younger than the window hands over with b = 0, no pins, and a peer whose state
/// is pruned, so the sync starts past 0.
#[test]
fn young_chain_sync_does_not_need_pruned_data() {
    run(|ctx| async move {
        let chain = chain(&ctx, "young", true).await;
        let pruned = peer_state(&ctx, &chain, X, "probe").await;
        assert!(offer_of(&pruned).await.range.start > 0);
        assert!(chain.peer.history().pins(0).await.unwrap().is_empty());
        let (store, responses) = hand_over(&ctx, &chain, X, 0, None, "a").await.unwrap();
        assert_eq!(responses, responses_for(X, 0));
        assert_handed_over(&ctx, store, &chain, X, 0).await;
    });
}
