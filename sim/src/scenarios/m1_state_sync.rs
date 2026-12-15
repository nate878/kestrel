//! M1 state sync (decision 0053, D-5; storage Y1–Y5). n = 4, idle, healthy links.
//!
//! Member 3 is killed and loses its store and marshal's data, keeping its signer record and
//! vote journal. It restarts with `Begin::Sync`: it takes a peer's offer as X, verified through
//! its finalization, syncs the state, backfills and finishes the handover over the sync
//! channel's resolver, then opens through G4 and runs.
//!
//! - `m1_state_sync_young_chain`: a young chain (Y4: b = 0). Bars: the member starts at an X
//!   above genesis, then votes, stores and finalizes a block built after its restart; one chain
//!   at the end.
//! - `m1_state_sync_restarts`: the syncing start is killed before it finishes (before marshal
//!   holds X) and resumes; once synced, a plain restart opens the synced stores as they are
//!   (after marshal installs X; AP6). Bars as above, after each restart.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _, Spawner as _, Supervisor as _};

use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 4;
const LOST: usize = 3;
/// How long the restarted member has to finalize a block built after its restart.
const RESUME: Duration = Duration::from_secs(60);
const STEP: Duration = Duration::from_millis(100);

fn tip(sim: &Coded, i: usize) -> u64 {
    sim.tip(i).map_or(0, |t| t.height)
}

/// A run with every member started and the chain past genesis.
async fn running(context: commonware_runtime::deterministic::Context, seed: u64) -> Coded {
    let mut sim = Coded::new(
        context,
        Validators::equal(N),
        Home::healthy(seed),
        Load::IDLE,
    )
    .await;
    sim.start_all().await;
    while tip(&sim, 0) < 20 {
        sim.context.sleep(STEP).await;
    }
    sim
}

/// Waits until `LOST` finalizes a block built after `since` (ms); how long that took.
async fn finalizes_after(sim: &Coded, since: u64) -> u64 {
    finalized_after(sim, LOST, since).await
}

/// Waits until `member` finalizes a block built after `since` (ms); how long that took.
async fn finalized_after(sim: &Coded, member: usize, since: u64) -> u64 {
    loop {
        let built = sim.meter.built_between(since, u64::MAX);
        if built
            .iter()
            .any(|(block, _)| sim.meter.finalized_at(member, block).is_some())
        {
            return ms(sim.context.current()) - since;
        }
        assert!(
            ms(sim.context.current()) - since <= RESUME.as_millis() as u64,
            "member {member} finalized no block built within {RESUME:?} of its restart"
        );
        sim.context.sleep(STEP).await;
    }
}

/// Kills `LOST` and removes its stores and marshal's data.
async fn lose(sim: &mut Coded) {
    sim.kill(LOST).await;
    sim.lose_stores(LOST);
    // The others move on without it: three of four hold more than two thirds of the stake.
    sim.context.sleep(Duration::from_secs(2)).await;
}

fn young_chain(seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = running(context, seed).await;
        lose(&mut sim).await;
        let restarted = ms(sim.context.current());
        sim.start(LOST).await;
        let x = tip(&sim, LOST);
        assert!(x > 0, "member {LOST} synced to genesis");
        let resumed = finalizes_after(&sim, restarted).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        let tips = sim.agreed_tips().await;
        println!(
            "m1_state_sync_young_chain: member {LOST} synced to X = {x} and finalized a new \
             block {resumed} ms after its restart; tips {tips:?}"
        );
    });
}

fn restarts(seed: u64) {
    runner(seed, Duration::from_secs(400)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::FIRST_SENDS,
        )
        .await;
        sim.start_all().await;
        while tip(&sim, 0) < 60 {
            sim.context.sleep(STEP).await;
        }
        lose(&mut sim).await;
        // Killed while it syncs, once it holds some state: nothing is installed yet.
        let Err(starting) = sim.start_until(LOST, |sim| fetched(sim) > 0).await else {
            unreachable!("the sync finished before it was killed")
        };
        starting.abort().await;
        sim.context.sleep(Duration::from_secs(1)).await;
        let restarted = ms(sim.context.current());
        sim.start(LOST).await;
        let x = tip(&sim, LOST);
        assert!(x > 0, "member {LOST} synced to genesis");
        let first = finalizes_after(&sim, restarted).await;

        // Synced, it commits past X (marshal installed X and delivers after it), then restarts
        // as any member does.
        while tip(&sim, LOST) <= x {
            sim.context.sleep(STEP).await;
        }
        let before = tip(&sim, LOST);
        let serves = served(&sim);
        assert!(serves > 0, "the first sync was served by no member");
        sim.kill(LOST).await;
        sim.context.sleep(Duration::from_secs(1)).await;
        let again = ms(sim.context.current());
        sim.start(LOST).await;
        assert!(tip(&sim, LOST) >= before, "the synced stores lost heights");
        // It opened its own stores: no member served it a sync request.
        assert_eq!(served(&sim), serves, "the restart synced again");
        let second = finalizes_after(&sim, again).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        println!(
            "m1_state_sync_restarts: resumed to X = {x}, finalizing after {first} ms; restarted \
             from its synced stores at {before}, finalizing after {second} ms"
        );
    });
}

/// The state operations `LOST`'s current syncing start has accepted, from its sync progress
/// metric.
fn fetched(sim: &Coded) -> u64 {
    fetched_by(sim, LOST)
}

/// Sync requests every member has served, from CW's resolver metric.
fn served(sim: &Coded) -> u64 {
    commonware_runtime::Metrics::encode(&sim.context)
        .lines()
        .filter(|l| l.starts_with("coded_sync_resolver_serve_total") && l.contains("Success"))
        .filter_map(|l| l.rsplit(' ').next()?.parse::<u64>().ok())
        .sum()
}

/// As [`fetched`], for `member`.
fn fetched_by(sim: &Coded, member: usize) -> u64 {
    commonware_runtime::Metrics::encode(&sim.context)
        .lines()
        .filter(|l| {
            l.contains("join_progress_operations") && l.contains(&format!("node=\"{member}\""))
        })
        .filter_map(|l| l.rsplit(' ').next()?.parse::<u64>().ok())
        .sum()
}

fn limit(seed: u64) {
    use kestrel_execution::state::FETCH_BATCH;
    use kestrel_node::sync::begin::SYNC_LIMIT;
    runner(seed, Duration::from_secs(2_700)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N),
            Home::healthy(seed),
            Load::FIRST_SENDS,
        )
        .await;
        sim.start_all().await;
        while tip(&sim, 0) < 200 {
            sim.context.sleep(STEP).await;
        }
        let range = {
            let shared = sim.store(0).expect("member 0").shared();
            let slot = shared.read().await;
            let (_, offer) = slot
                .as_ref()
                .expect("member 0")
                .sync_offer()
                .await
                .expect("offer");
            offer.range.end - offer.range.start
        };
        lose(&mut sim).await;
        // Its peers all stop once it holds some state: the sync cannot finish.
        let started = sim.context.current();
        let Err(starting) = sim.start_until(LOST, |sim| fetched(sim) >= 2_000).await else {
            unreachable!("the sync finished before any peer stopped")
        };
        let held = fetched(&sim);
        for i in 0..N - 1 {
            sim.kill(i).await;
        }
        let stop = starting
            .ready()
            .await
            .err()
            .expect("the syncing start stops");
        let waited = sim
            .context
            .current()
            .duration_since(started)
            .unwrap_or_default();
        assert!(stop.contains("30 minutes"), "{stop}");
        assert!(
            waited >= SYNC_LIMIT && waited < SYNC_LIMIT + Duration::from_secs(5),
            "stopped after {waited:?}"
        );

        // Restarted with its peers back, it resumes from what it stored.
        sim.start_all_but(LOST).await;
        let range_again = {
            let shared = sim.store(0).expect("member 0").shared();
            let slot = shared.read().await;
            let (_, offer) = slot
                .as_ref()
                .expect("member 0")
                .sync_offer()
                .await
                .expect("offer");
            offer.range.end - offer.range.start
        };
        let restarted = ms(sim.context.current());
        // The first start's metrics went with it (CW unregisters a dropped metric), and the
        // second's go when it finishes: sampled while it runs, each millisecond, so at most its
        // last batch is missed.
        let most = core::cell::Cell::new(0);
        let second = sim
            .start_until(LOST, |sim| {
                most.set(most.get().max(fetched(sim)));
                false
            })
            .await;
        assert!(
            matches!(second, Ok(Ok(()))),
            "the restart did not start: {:?}",
            second.err().map(|_| ())
        );
        let again = most.get();
        assert!(
            again > 0,
            "the restart fetched nothing it was seen fetching"
        );
        let resumed = finalizes_after(&sim, restarted).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        println!(
            "m1_state_sync_limit: range {range} operations; {held} fetched before the limit \
             ({waited:?}); {again} after the restart, for a range of {range_again}; finalized \
             after {resumed} ms"
        );
        // Y1.5 keeps only durable journal sections, less the undurable tail CW can lose. A
        // production section is 2^16 operations, so this whole sync is within that tail, and the
        // restart, at a later X, fetches its range once more, and no more than once.
        assert!(
            again <= range_again + 2 * FETCH_BATCH,
            "the restart fetched {again} operations for a range of {range_again}"
        );
    });
}

/// A sync reply frame of `len` bytes answering request `id`: the resolver's response framing
/// around `len − 12` bytes that are no reply (CW `p2p/wire.rs:164-171` reads them unbounded).
fn garbage_reply(id: u64, len: usize) -> Vec<u8> {
    use commonware_codec::Encode as _;
    let data = bytes::Bytes::from(vec![0xee; len - 12]);
    let mut frame = id.to_be_bytes().to_vec();
    frame.push(1);
    frame.extend_from_slice(&data.encode());
    assert_eq!(frame.len(), len, "a 3-byte length varint");
    frame
}

fn max_reply(seed: u64) {
    use commonware_p2p::{Receiver as _, Recipients, Sender as _};
    use kestrel_node::channels::{SYNC, SYNC_REPLY_MAX, quota};
    // Members 0–3 run; 4 answers one byte over the frame's limit, 5 exactly at it; 6 syncs.
    // Five of seven finalize, so the chain runs before and after the sync.
    const N7: usize = 7;
    const OVER: usize = 4;
    const EXACT: usize = 5;
    const SYNCS: usize = 6;
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N7),
            Home::healthy(seed),
            Load::FIRST_SENDS,
        )
        .await;
        sim.start_all_but_these(&[OVER, EXACT]).await;
        while tip(&sim, 0) < 40 {
            sim.context.sleep(STEP).await;
        }
        let counts: Vec<_> = (0..2)
            .map(|_| std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0)))
            .collect();
        let mut fakes = Vec::new();
        for ((member, len), answered) in [(OVER, SYNC_REPLY_MAX + 1), (EXACT, SYNC_REPLY_MAX)]
            .into_iter()
            .zip(counts.iter().cloned())
        {
            let key = sim.validators.keys[member].clone();
            let (mut replies, mut requests) = sim
                .oracle
                .control(key)
                .register(SYNC, quota(SYNC))
                .await
                .expect("register");
            fakes.push(sim.context.child("fake").spawn(move |_| async move {
                while let Ok((from, request)) = requests.recv().await {
                    let request: &[u8] = request.as_ref();
                    let Some(id) = request.get(..8).and_then(|b| <[u8; 8]>::try_from(b).ok())
                    else {
                        continue;
                    };
                    let frame = garbage_reply(u64::from_be_bytes(id), len);
                    if !replies.send(Recipients::One(from), frame, false).is_empty() {
                        answered.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                    }
                }
            }));
        }

        sim.kill(SYNCS).await;
        sim.lose_stores(SYNCS);
        sim.context.sleep(Duration::from_secs(2)).await;
        // Once it holds some state, the real members stop: its next requests reach only the
        // fakes. Then they come back, and the sync completes from them.
        let Err(starting) = sim
            .start_until(SYNCS, |sim| fetched_by(sim, SYNCS) > 0)
            .await
        else {
            unreachable!("the sync finished before the real members stopped")
        };
        for i in 0..OVER {
            sim.kill(i).await;
        }
        sim.context.sleep(Duration::from_secs(60)).await;
        sim.start_all_but_these(&[OVER, EXACT, SYNCS]).await;
        let restarted = ms(sim.context.current());
        let node = starting.ready().await.expect("member 6 starts");
        sim.adopt(SYNCS, node);
        let x = tip(&sim, SYNCS);
        for fake in fakes {
            fake.abort();
        }
        let syncs = sim.validators.keys[SYNCS].clone();
        let blocked = sim.oracle.blocked().await.unwrap_or_default();
        let by =
            |member: usize| blocked.contains(&(syncs.clone(), sim.validators.keys[member].clone()));
        let [over, exact] = [0, 1].map(|i| counts[i].load(std::sync::atomic::Ordering::Relaxed));
        // Each fake answered: the oversized frames reached the transport's limit check.
        assert!(
            over >= 1 && exact >= 1,
            "answers: over {over}, exact {exact}"
        );
        let answered = over + exact;
        assert!(
            by(EXACT),
            "member {SYNCS} did not block member {EXACT} for its garbage reply"
        );
        assert!(!by(OVER), "member {SYNCS} acted on an oversized frame");
        let resumed = finalized_after(&sim, SYNCS, restarted).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        println!(
            "m1_state_sync_max_reply: {answered} garbage replies; member {SYNCS} blocked member \
             {EXACT} (exactly at the frame's limit), not member {OVER} (one byte over), synced to \
             X = {x} and finalized after {resumed} ms"
        );
    });
}

/// Member `asker`'s fetch of an offer, decoded.
async fn offer_from(sim: &Coded, asker: usize) -> kestrel_node::sync::key::Tip {
    use commonware_codec::DecodeExt as _;
    use kestrel_node::sync::key::{Key, Tip};
    let fetch = sim.sync(asker).expect("running").fetch;
    let mut asked = fetch.request(Key::Offer).expect("the request");
    let reply = asked.next().await.expect("an offer");
    let tip = Tip::decode(reply.value.clone()).expect("a tip");
    reply.accept();
    tip
}

fn offer_names_another_block(seed: u64) {
    use commonware_codec::{DecodeExt as _, Encode as _};
    use commonware_p2p::{Receiver as _, Recipients, Sender as _};
    use kestrel_node::channels::{SYNC, quota};
    use kestrel_node::sync::key::{Key, Tip};
    // Members 0–4 run; 5 offers a header with another block's finalization; 6 syncs. Six of
    // seven run before, and six after.
    const N7: usize = 7;
    const SPLICER: usize = 5;
    const SYNCS: usize = 6;
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Coded::new(
            context,
            Validators::equal(N7),
            Home::healthy(seed),
            Load::IDLE,
        )
        .await;
        sim.start_all_but(SPLICER).await;
        while tip(&sim, 0) < 20 {
            sim.context.sleep(STEP).await;
        }
        // Two real offers at different heights; the header of one with the other's
        // finalization, each valid on its own.
        let first = offer_from(&sim, 1).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        let later = offer_from(&sim, 1).await;
        assert_ne!(first.header, later.header);
        let spliced = Tip {
            finalization: later.finalization.clone(),
            ..first
        };
        let (mut replies, mut requests) = sim
            .oracle
            .control(sim.validators.keys[SPLICER].clone())
            .register(SYNC, quota(SYNC))
            .await
            .expect("register");
        let value = bytes::Bytes::from(spliced.encode().to_vec());
        let offered = std::sync::Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let counted = offered.clone();
        let splicer = sim.context.child("splicer").spawn(move |_| async move {
            while let Ok((from, request)) = requests.recv().await {
                let request: &[u8] = request.as_ref();
                let (Some(id), Some(key)) = (request.get(..8), request.get(9..)) else {
                    continue;
                };
                let Ok(Key::Offer) = Key::decode(bytes::Bytes::copy_from_slice(key)) else {
                    continue;
                };
                let mut frame = id.to_vec();
                frame.push(1);
                frame.extend_from_slice(&value.encode());
                if !replies.send(Recipients::One(from), frame, false).is_empty() {
                    counted.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                }
            }
        });

        sim.kill(SYNCS).await;
        sim.lose_stores(SYNCS);
        // Only the splicer answers at first.
        for i in 0..SPLICER {
            sim.kill(i).await;
        }
        let syncs = sim.validators.keys[SYNCS].clone();
        let spliced_key = sim.validators.keys[SPLICER].clone();
        let answered = |_: &Coded| offered.load(std::sync::atomic::Ordering::Relaxed) > 0;
        let Err(starting) = sim.start_until(SYNCS, answered).await else {
            unreachable!("member {SYNCS} started on the spliced offer")
        };
        let mut waited = Duration::ZERO;
        while !sim
            .oracle
            .blocked()
            .await
            .unwrap_or_default()
            .contains(&(syncs.clone(), spliced_key.clone()))
        {
            assert!(
                waited < Duration::from_secs(30),
                "member {SPLICER} was never blocked"
            );
            sim.context.sleep(STEP).await;
            waited += STEP;
        }
        sim.start_all_but_these(&[SPLICER, SYNCS]).await;
        let restarted = ms(sim.context.current());
        let node = starting
            .ready()
            .await
            .expect("the syncing start does not halt");
        sim.adopt(SYNCS, node);
        splicer.abort();
        let x = tip(&sim, SYNCS);
        let resumed = finalized_after(&sim, SYNCS, restarted).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        sim.check().await;
        println!(
            "m1_state_sync_offer_names_another_block: member {SYNCS} blocked member {SPLICER} \
             for an offer whose finalization names another block, then synced to X = {x} and \
             finalized after {resumed} ms"
        );
    });
}

/// A member that lost its stores syncs them from its peers on a young chain and finalizes
/// again.
#[test]
fn m1_state_sync_young_chain() {
    young_chain(0x8c1);
}

/// A syncing start killed part-way resumes, and a synced member restarts from its stores.
#[test]
fn m1_state_sync_restarts() {
    restarts(0x8c2);
}

/// D-10: a syncing start that cannot finish stops with the sync error at 30 minutes; restarted,
/// it completes, fetching its range at most once more (Y1.5 keeps only durable sections).
#[test]
#[ignore = "nightly: 30 simulated minutes, about 5 minutes to run"]
fn m1_state_sync_limit() {
    limit(0x8c3);
}

/// A reply of exactly the sync frame's limit that is no reply is decoded, refused and its
/// sender blocked; one byte over is dropped by the transport; the sync completes from the
/// others.
#[test]
fn m1_state_sync_max_reply() {
    max_reply(0x8c4);
}

/// D-5: an offer whose finalization names another block blocks its peer; the syncing start does
/// not halt, and completes from honest peers.
#[test]
fn m1_state_sync_offer_names_another_block() {
    offer_names_another_block(0x8c5);
}
