//! The signer on the real node (M1 PR 6g; signer K1–K3, K5; network D2). n = 4, idle, healthy
//! links; every member votes through its signer record. The victim's record halts at a crash
//! point (`coded/crash.rs`) or its storage is changed while it is down; the others run on.
//!
//! - `binding_written_after_first_vote` (K3): BINDING records the first vote of epoch 0; with a
//!   crash between the vote's journal sync and the record's first sync, the next start writes it
//!   (K1 step 6) before the key is used.
//! - `journaled_vote_then_lost_journal_retires` (decision 0046's sequence through the engine): a
//!   durable vote whose K3 write was lost, a start that stops before voting, then a lost journal.
//!   K1 step 6 recorded the vote at that start, so the key never starts again.
//! - `k1_step6_interrupted_at_each_sync`: the next start votes, and never in conflict with a
//!   journaled vote.
//! - `damaged_journal_stays_stopped` (K2), then `retire_on_missing_partition` (K1 step 5).
//! - `voter_panic_stops_the_node`: the voter's panic on the damaged journal ends the whole run;
//!   nothing catches it (decision 0047).
//! - `retire_on_lost_signer_record_after_voting` (network D2; decision 0040, D-5): a lost record,
//!   or one lost copy, stops the voter with `Missing`.
//!
//! Each run ends with the run's checks: no member released two conflicting votes (D4), and no
//! finalize before its block was durable (B3).

use std::time::Duration;

use bytes::Buf;
use commonware_codec::{EncodeSize, Error as CodecError, Read, Write as CodecWrite};
use commonware_consensus::simplex::types::Artifact;
use commonware_cryptography::certificate::Verifier as _;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_runtime::{
    Clock as _, ReadOptions, Runner as _, Spawner as _, Storage as _, Supervisor as _,
};
use commonware_storage::journal::segmented::variable::{Config as JConfig, Journal};
use commonware_utils::{NZU16, NZUsize};
use kestrel_consensus::scheme::Scheme;
use kestrel_signer::{Binding, Record, journal_partition};

use crate::coded::Commit;

use crate::coded::crash::At;
use crate::coded::ns::{self, Ns};
use crate::coded::run::{Began, Coded};
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::network::Home;

const N: usize = 4;
const VICTIM: usize = 1;
const STEP: Duration = Duration::from_millis(10);

pub(crate) async fn committee(
    context: commonware_runtime::deterministic::Context,
    seed: u64,
) -> Coded {
    Coded::new(
        context,
        Validators::equal(N),
        Home::healthy(seed),
        Load::IDLE,
    )
    .await
}

pub(crate) fn chain(sim: &Coded) -> [u8; 32] {
    kestrel_protocol::genesis::chain_id(&sim.genesis).0
}

/// Member `i`'s namespace, for reading or changing its storage while it is down.
pub(crate) fn ns(sim: &Coded, i: usize) -> Ns {
    Ns::member(
        sim.context.child("signer_check"),
        ns::prefix(i),
        sim.members[i].clone(),
    )
}

/// Member `i`'s voter journal partition (unprefixed).
pub(crate) fn journal(sim: &Coded) -> String {
    journal_partition(&chain(sim), 0)
}

/// BINDING in a stopped member's record.
pub(crate) async fn binding(sim: &Coded, i: usize) -> Option<Binding> {
    Record::open(ns(sim, i))
        .await
        .expect("open the member's record")
        .binding()
}

/// Whether a stopped member's record still holds KEY.
async fn has_key(sim: &Coded, i: usize) -> bool {
    Record::open(ns(sim, i))
        .await
        .expect("open the member's record")
        .has_key()
}

pub(crate) fn voted(sim: &Coded, voted: bool) -> Option<Binding> {
    Some(Binding {
        chain_id: chain(sim),
        voted,
        last_voted_epoch: 0,
    })
}

/// Waits until member `i` has released more than `count` votes.
pub(crate) async fn votes_past(sim: &Coded, i: usize, count: u64, what: &str) {
    let mut waited = Duration::ZERO;
    while sim.ledger.released_by(i) <= count {
        assert!(
            waited < Duration::from_secs(30),
            "{what}: member {i} sent no vote"
        );
        sim.context.sleep(STEP).await;
        waited += STEP;
    }
}

/// Waits until member `i`'s record halts at its armed point.
pub(crate) async fn halted(sim: &Coded, i: usize) {
    let mut waited = Duration::ZERO;
    while sim.members[i].crash.halted().is_none() {
        assert!(
            waited < Duration::from_secs(30),
            "member {i} never reached its crash point"
        );
        sim.context.sleep(Duration::from_millis(1)).await;
        waited += Duration::from_millis(1);
    }
}

/// Starts the committee with the victim's record armed at its first write's first sync (K3),
/// and kills the victim there: its first vote is journaled and released, and BINDING still says
/// it never voted.
async fn crash_before_first_binding(sim: &mut Coded) {
    sim.members[VICTIM].crash.arm(At::Before, 1);
    sim.start_all().await;
    halted(sim, VICTIM).await;
    sim.kill(VICTIM).await;
    assert!(
        sim.ledger.released_by(VICTIM) > 0,
        "no vote before K3's write"
    );
    let journaled = ns(sim, VICTIM).scan(&journal(sim)).await;
    assert!(journaled.is_ok_and(|b| !b.is_empty()), "no journal");
    assert_eq!(binding(sim, VICTIM).await, voted(sim, false));
}

/// Lets the others finalize a while, then runs the run's checks.
pub(crate) async fn finish(sim: &mut Coded) {
    let from = crate::meter::ms(sim.context.current());
    sim.meter.open(sim.context.current());
    sim.context.sleep(Duration::from_secs(5)).await;
    let report = sim.finish(from, Duration::from_secs(2)).await;
    assert!(report.final_blocks > 0, "no block finalized");
}

/// Signer K3: BINDING = (c, 1, 0) after the first vote. With a crash between the vote's journal
/// sync and the record's first sync, BINDING is still unvoted, and the next start writes it
/// (K1 step 6) before its engine runs: the member is halted after step 6's second sync and
/// BINDING read before any replay or new vote (Codex 6g, Medium 1). Then it votes again.
#[test]
fn binding_written_after_first_vote() {
    runner(0x5160, Duration::from_secs(300)).start(|context| async move {
        let mut sim = committee(context, 0x5160).await;
        // Healthy: member 0's first vote is recorded while it runs.
        sim.start_all().await;
        votes_past(&sim, 0, 0, "member 0").await;
        sim.context.sleep(Duration::from_secs(1)).await;
        sim.kill(0).await;
        assert_eq!(binding(&sim, 0).await, voted(&sim, true));
        sim.start(0).await;
        finish(&mut sim).await;
    });
    runner(0x5161, Duration::from_secs(300)).start(|context| async move {
        let mut sim = committee(context, 0x5161).await;
        crash_before_first_binding(&mut sim).await;
        let sent = sim.ledger.released_by(VICTIM);
        sim.members[VICTIM].crash.arm(At::After, 2);
        let began = sim.start_or_halt(VICTIM).await;
        assert!(matches!(began, Began::Halted), "{began:?}");
        assert_eq!(
            sim.ledger.released_by(VICTIM),
            sent,
            "a vote before the engine"
        );
        assert_eq!(binding(&sim, VICTIM).await, voted(&sim, true));
        sim.start(VICTIM).await;
        votes_past(&sim, VICTIM, sent, "after its restart").await;
        finish(&mut sim).await;
    });
}

/// Member `i`'s `start::start`, and then a stop: no engine runs, so its voter neither replays
/// nor votes.
async fn start_only(sim: &Coded, i: usize) {
    let genesis = sim.genesis.clone();
    let task = ns(sim, i).spawn(move |context| async move {
        let running = kestrel_node::start::start(
            context.child("node"),
            kestrel_node::start::Config {
                layout: crate::coded::node::layout(),
                genesis,
                votes: true,
                charge: None,
                begin: kestrel_node::start::Begin::Genesis,
            },
        )
        .await;
        assert!(
            running.is_ok_and(|r| r.key.is_some()),
            "the start-only start"
        );
    });
    task.await.expect("the start-only start");
    // Its children (the record's task among them) end with it, within a tick.
    sim.context.sleep(Duration::from_millis(1)).await;
}

/// Decision 0046's sequence through the real engine: the victim votes, its K3 write is lost,
/// it restarts and stops before voting again (before its engine, so its replay reported
/// nothing), and its journal is lost. A replay of votes all at or below the voter's floor
/// reports none of them (CW `voter/actor.rs:1166-1168`), so for the record it is the same as
/// no replay: step 6 is the only writer either way (Codex 6g, Medium 1). K1 step 6 recorded the vote at that start, so the key
/// never starts again: the next start retires it (K1 step 5).
#[test]
fn journaled_vote_then_lost_journal_retires() {
    runner(0x5162, Duration::from_secs(300)).start(|context| async move {
        let mut sim = committee(context, 0x5162).await;
        crash_before_first_binding(&mut sim).await;
        start_only(&sim, VICTIM).await;
        let sent = sim.ledger.released_by(VICTIM);

        ns(&sim, VICTIM)
            .remove(&journal(&sim), None)
            .await
            .expect("lose the journal");
        let stop = sim
            .try_start(VICTIM)
            .await
            .expect_err("the key starts again");
        assert!(stop.contains("journal missing for epoch 0"), "{stop}");
        assert!(!has_key(&sim, VICTIM).await, "K5 left KEY");
        assert_eq!(binding(&sim, VICTIM).await, voted(&sim, true));
        sim.context.sleep(Duration::from_secs(5)).await;
        assert_eq!(sim.ledger.released_by(VICTIM), sent, "a retired key voted");
        finish(&mut sim).await;
    });
}

/// K1 step 6's write interrupted before or after each of its syncs at start (deferred from
/// 6c): the next start runs, BINDING ends voted, and the member never sends a vote conflicting
/// with one it journaled (the run's D4 check).
#[test]
fn k1_step6_interrupted_at_each_sync() {
    for (case, (at, nth)) in [
        (At::Before, 1),
        (At::After, 1),
        (At::Before, 2),
        (At::After, 2),
    ]
    .into_iter()
    .enumerate()
    {
        let seed = 0x5170 + case as u64;
        runner(seed, Duration::from_secs(300)).start(|context| async move {
            let mut sim = committee(context, seed).await;
            crash_before_first_binding(&mut sim).await;
            sim.members[VICTIM].crash.arm(at, nth);
            let began = sim.start_or_halt(VICTIM).await;
            assert!(matches!(began, Began::Halted), "{at:?} {nth}: {began:?}");
            let sent = sim.ledger.released_by(VICTIM);
            sim.start(VICTIM).await;
            votes_past(&sim, VICTIM, sent, "after the interrupted start").await;
            sim.kill(VICTIM).await;
            assert_eq!(binding(&sim, VICTIM).await, voted(&sim, true));
            sim.start(VICTIM).await;
            finish(&mut sim).await;
        });
    }
}

/// An item that is any bytes: the journal's codec for appending one that the voter's codec
/// cannot decode.
struct Raw(Vec<u8>);

impl CodecWrite for Raw {
    fn write(&self, buf: &mut impl bytes::BufMut) {
        buf.put_slice(&self.0);
    }
}

impl EncodeSize for Raw {
    fn encode_size(&self) -> usize {
        self.0.len()
    }
}

impl Read for Raw {
    type Cfg = ();
    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, CodecError> {
        let mut bytes = vec![0; buf.remaining()];
        buf.copy_to_slice(&mut bytes);
        Ok(Self(bytes))
    }
}

/// The voter's journal of a stopped member, opened as the voter opens it (`engine.rs`), with
/// items read as raw bytes.
async fn raw_journal(sim: &Coded, i: usize, label: &'static str) -> Journal<Ns, Raw> {
    let mut recovery = Journal::init(
        ns(sim, i).child(label),
        JConfig {
            partition: journal(sim),
            compression: None,
            codec_config: (),
            page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
            write_buffer: NZUsize!(1024 * 1024),
            replay_buffer: NZUsize!(1024 * 1024),
        },
        ReadOptions::DONT_CACHE,
    )
    .await
    .expect("open the journal");
    while let Some(item) = recovery.next().await {
        item.expect("replay the journal as bytes");
    }
    recovery.finish().expect("finish the journal's recovery")
}

/// Runs the committee, then damages the victim's journal while it is down: a complete,
/// checksummed item in its newest section that no artifact decodes from (tag 0xff).
async fn damaged(seed: u64, context: commonware_runtime::deterministic::Context) -> Coded {
    let mut sim = committee(context, seed).await;
    sim.start_all().await;
    votes_past(&sim, VICTIM, 4, "before the damage").await;
    sim.kill(VICTIM).await;
    let journal = raw_journal(&sim, VICTIM, "damage").await;
    let section = journal.newest_section().expect("a journaled section");
    let (journal, _, _) = journal
        .append(section, &Raw(vec![0xff; 8]))
        .await
        .expect("append the damage");
    drop(journal.sync(section).await.expect("sync the damage"));
    sim
}

/// The panic message a run ended with.
fn panic_of(run: impl FnOnce() + std::panic::UnwindSafe) -> String {
    let payload = std::panic::catch_unwind(run).expect_err("the run ended without a panic");
    payload
        .downcast_ref::<String>()
        .cloned()
        .or_else(|| payload.downcast_ref::<&str>().map(|s| s.to_string()))
        .unwrap_or_default()
}

/// Signer K2: a journal CW cannot replay stops the node at every start. The damaged item
/// survives a failed replay (CW repairs only torn tails, `variable.rs` Repair), so each start
/// fails the same way; the run's own restart then panics in the voter.
#[test]
fn damaged_journal_stays_stopped() {
    let message = panic_of(|| {
        runner(0x5180, Duration::from_secs(300)).start(|context| async move {
            let mut sim = damaged(0x5180, context).await;
            for _ in 0..2 {
                let mut replay = Journal::<Ns, Artifact<Scheme, Commit>>::init(
                    ns(&sim, VICTIM).child("replay"),
                    JConfig {
                        partition: journal(&sim),
                        compression: None,
                        codec_config: sim.validators.scheme(0).certificate_codec_config(),
                        page_cache: CacheRef::new(NZU16!(1024), NZUsize!(10)),
                        write_buffer: NZUsize!(1024 * 1024),
                        replay_buffer: NZUsize!(1024 * 1024),
                    },
                    ReadOptions::DONT_CACHE,
                )
                .await
                .expect("open the journal");
                let mut failed = false;
                while let Some(item) = replay.next().await {
                    if item.is_err() {
                        failed = true;
                        break;
                    }
                }
                assert!(failed, "the damaged item replayed");
            }
            let _ = sim.try_start(VICTIM).await;
            sim.context.sleep(Duration::from_secs(5)).await;
            unreachable!("the member started on a damaged journal");
        });
    });
    assert!(message.contains("unable to replay journal"), "{message}");
}

/// The operator's path out of K2 by deleting the partition: K1 step 5 retires the key.
#[test]
fn retire_on_missing_partition() {
    runner(0x5180, Duration::from_secs(300)).start(|context| async move {
        let mut sim = damaged(0x5180, context).await;
        let sent = sim.ledger.released_by(VICTIM);
        ns(&sim, VICTIM)
            .remove(&journal(&sim), None)
            .await
            .expect("delete the journal");
        let stop = sim
            .try_start(VICTIM)
            .await
            .expect_err("the key starts again");
        assert!(stop.contains("journal missing for epoch 0"), "{stop}");
        assert!(!has_key(&sim, VICTIM).await, "K5 left KEY");
        // Retired for good: the next start finishes nothing new and still exits.
        let again = sim
            .try_start(VICTIM)
            .await
            .expect_err("the key starts again");
        assert!(again.contains("Consensus key retired"), "{again}");
        assert_eq!(sim.ledger.released_by(VICTIM), sent, "a retired key voted");
        finish(&mut sim).await;
    });
}

/// Decision 0047: the voter's panic is not caught. It ends the whole run, as it ends the node's
/// process, and nothing after the start runs.
#[test]
fn voter_panic_stops_the_node() {
    let message = panic_of(|| {
        runner(0x5181, Duration::from_secs(300)).start(|context| async move {
            let mut sim = damaged(0x5181, context).await;
            let _ = sim.try_start(VICTIM).await;
            sim.context.sleep(Duration::from_secs(5)).await;
            unreachable!("the run went on after the voter's panic");
        });
    });
    assert!(message.contains("unable to replay journal"), "{message}");
}

/// Network D2, decision 0040 D-5: a voter whose record is lost after it voted, or which lost
/// one of CW's two copies, stops with `Missing`: never a fresh start, never a vote.
#[test]
fn retire_on_lost_signer_record_after_voting() {
    runner(0x5190, Duration::from_secs(300)).start(|context| async move {
        let mut sim = committee(context, 0x5190).await;
        sim.start_all().await;
        votes_past(&sim, VICTIM, 4, "before the loss").await;
        sim.kill(VICTIM).await;
        let sent = sim.ledger.released_by(VICTIM);
        let record = ns(&sim, VICTIM);
        record
            .remove(kestrel_signer::PARTITION, Some(b"left"))
            .await
            .expect("lose one copy");
        let stop = sim
            .try_start(VICTIM)
            .await
            .expect_err("started without a copy");
        assert!(stop.contains("the signer record is missing"), "{stop}");
        record
            .remove(kestrel_signer::PARTITION, None)
            .await
            .expect("lose the record");
        let stop = sim
            .try_start(VICTIM)
            .await
            .expect_err("started without a record");
        assert!(stop.contains("the signer record is missing"), "{stop}");
        sim.context.sleep(Duration::from_secs(2)).await;
        assert_eq!(
            sim.ledger.released_by(VICTIM),
            sent,
            "a member without a record voted"
        );
        finish(&mut sim).await;
    });
}
