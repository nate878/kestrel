use super::*;
use crate::channels::{BACKFILL, CERTIFICATES, RESOLVER, SHARDS, VOTES, quota};
use crate::pool::Admission;
use crate::start::{self, start};
use commonware_consensus::simplex::elector::{Elector as _, Terms};
use commonware_p2p::simulated::{self, Oracle};
use commonware_runtime::{Runner as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::ordered::Set;
use commonware_utils::sync::AsyncMutex;
use kestrel_crypto::composite::CompositePurpose;
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::store::testing::{TestStore, layout};
use kestrel_execution::store::testing_chain::genesis;

type Ctx = deterministic::Context;
type Channel = (
    simulated::Sender<ValidatorKey, Ctx>,
    simulated::Receiver<ValidatorKey>,
);

fn keys() -> Vec<ValidatorKey> {
    let admitted = kestrel_execution::genesis::admit(&genesis(4, 1)).unwrap();
    admitted
        .committee()
        .members()
        .iter()
        .map(|m| m.key.clone())
        .collect()
}

/// The testing chain's member keys are `from_bytes(&[i + 1; 64])`, i < 4.
fn member_key(seed: u8) -> Box<CompositeSigningKey> {
    Box::new(
        CompositeSigningKey::from_bytes(&[seed; 64], CompositePurpose::ValidatorConsensus).unwrap(),
    )
}

/// O-C6: the engine is built with the pinned leader configuration: round robin with rotating
/// terms (term length 1, no stall timeout, no optimistic views).
#[test]
fn engine_config_is_pinned() {
    let participants: Set<ValidatorKey> = keys().try_into().unwrap();
    let elector = <Elector as commonware_consensus::simplex::elector::Config<Scheme>>::build(
        pinned_elector(),
        &participants,
    );
    assert_eq!(elector.terms(), Terms::rotating());
}

/// A provisioned store, started without a vote record (the key is handed to the engine
/// directly), and a simulated network for the committee.
async fn node(
    ctx: &Ctx,
) -> (
    Running<Ctx, EightCap, commonware_parallel::Sequential>,
    Oracle<ValidatorKey, Ctx>,
) {
    let g = genesis(4, 1);
    TestStore::create(ctx.child("create"), &layout("node"), &g.encode())
        .await
        .unwrap();
    let running = start(
        ctx.child("node"),
        start::Config {
            layout: layout("node"),
            genesis: g.encode(),
            votes: false,
            charge: None,
        },
    )
    .await
    .unwrap();
    let (network, oracle) = simulated::Network::new_with_split_peers(
        ctx.child("network"),
        simulated::Config {
            max_size: 2 * 1024 * 1024,
            max_peers_per_set: NZUsize!(4),
            disconnect_on_block: true,
            tracked_peer_sets: NZUsize!(1),
        },
        keys(),
        [],
    )
    .await;
    network.start();
    (running, oracle)
}

async fn network(
    oracle: &Oracle<ValidatorKey, Ctx>,
    me: &ValidatorKey,
) -> Network<
    simulated::Sender<ValidatorKey, Ctx>,
    simulated::Receiver<ValidatorKey>,
    simulated::Manager<ValidatorKey, Ctx>,
    simulated::Control<ValidatorKey, Ctx>,
> {
    let control = oracle.control(me.clone());
    let register = async |id| -> Channel { control.register(id, quota(id)).await.unwrap() };
    Network {
        votes: register(VOTES).await,
        certificates: register(CERTIFICATES).await,
        resolver: register(RESOLVER).await,
        backfill: register(BACKFILL).await,
        shards: register(SHARDS).await,
        peers: oracle.manager(),
        blocker: control.clone(),
    }
}

fn config(ctx: &Ctx) -> Config<Ctx> {
    let g = genesis(4, 1);
    Config {
        genesis: g.encode().to_vec(),
        admission: Arc::new(AsyncMutex::new(Admission::new(
            ctx.child("admission"),
            *Chain::of(&g.encode()).unwrap().params(),
        ))),
        timeouts: Timeouts::HOME,
        tap: None,
    }
}

/// A member alone starts from genesis: Simplex opens the voter's partition for the chain and
/// marshal stores the genesis anchor. Aborting its handle stops every task it started. Started
/// again, it takes genesis from marshal's archive.
#[test]
fn engine_starts_and_restarts_from_genesis() {
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        let me = keys()[0].clone();
        let seed = (1..=4)
            .find(|&s| ValidatorKey::from(member_key(s).public_key()) == me)
            .unwrap();
        for run in ["first", "second"] {
            let mut handle = engine(
                ctx.child(run),
                &running,
                member_key(seed),
                config(&ctx),
                network(&oracle, &me).await,
            )
            .await
            .unwrap();
            ctx.sleep(Duration::from_secs(5)).await;
            assert!((&mut handle).now_or_never().is_none(), "{run}: stopped");
            for partition in [
                kestrel_signer::journal_partition(&running.chain_id.0, 0),
                format!("{MARSHAL}-finalized-blocks-key"),
            ] {
                assert!(ctx.scan(&partition).await.is_ok(), "{run}: {partition}");
            }
            assert!(running_tasks(&ctx, run) > 0, "{run}: nothing runs");
            handle.abort();
            ctx.sleep(Duration::from_secs(1)).await;
            // Aborting the handle stopped every task the engine started.
            assert_eq!(
                running_tasks(&ctx, run),
                0,
                "{run}: tasks outlive the abort"
            );
        }
    });
}

/// The tasks running under the context labelled `run`, from the runtime's task gauge.
fn running_tasks(ctx: &Ctx, run: &str) -> u64 {
    let prefix = format!("runtime_tasks_running{{name=\"{run}_");
    ctx.encode()
        .lines()
        .filter(|line| line.starts_with(&prefix))
        .filter_map(|line| line.rsplit(' ').next()?.parse::<u64>().ok())
        .sum()
}

/// A key outside the genesis committee never runs consensus.
#[test]
fn engine_refuses_a_key_outside_the_committee() {
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        let me = keys()[0].clone();
        let refused = engine(
            ctx.child("outsider"),
            &running,
            member_key(99),
            config(&ctx),
            network(&oracle, &me).await,
        )
        .await;
        assert!(
            matches!(refused, Err(Stop::Genesis(_))),
            "{:?}",
            refused.err()
        );
    });
}

/// The engine runs only the chain `start` checked: another genesis with the same validator keys
/// and other weights is refused before anything opens (Codex 6d round 2).
#[test]
fn engine_refuses_another_genesis() {
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        let me = keys()[0].clone();
        // The same keys, but the last member weighs 110, not 100: a valid committee of another
        // chain.
        let mut g = genesis(4, 1);
        let at = g.committee_record.len() - 8;
        g.committee_record[at..].copy_from_slice(&110u64.to_be_bytes());
        assert!(kestrel_execution::genesis::admit(&g).is_ok());
        let mut other = config(&ctx);
        other.genesis = g.encode().to_vec();
        let refused = engine(
            ctx.child("other"),
            &running,
            member_key(1),
            other,
            network(&oracle, &me).await,
        )
        .await;
        assert!(
            matches!(refused, Err(Stop::OtherChain { .. })),
            "{:?}",
            refused.err()
        );
        assert!(
            ctx.scan(&format!("{MARSHAL}-finalized-blocks-key"))
                .await
                .is_err()
        );
    });
}

/// Decision 0047 (owner, 2026-12-14): a panic in any of the engine's tasks (CW's marshal or
/// voter `expect` on a disk error) stops the whole process, never leaving a node half running.
/// Both of CW's runtimes are built not to catch task panics.
#[test]
fn runtimes_do_not_catch_task_panics() {
    assert!(!deterministic::Config::default().catch_panics());
    assert!(!commonware_runtime::tokio::Config::default().catch_panics());
}

/// The production runtime: a panic two tasks below the root ends `Runner::start` with it.
#[test]
#[should_panic(expected = "a nested task panicked")]
#[expect(clippy::panic, reason = "the panic under test")]
fn tokio_task_panic_stops_the_process() {
    let runner =
        commonware_runtime::tokio::Runner::new(commonware_runtime::tokio::Config::default());
    runner.start(|ctx| async move {
        ctx.child("outer").spawn(|ctx| async move {
            let _ = ctx
                .child("inner")
                .spawn(|_| async move { panic!("a nested task panicked") })
                .await;
        });
        ctx.sleep(Duration::from_secs(60)).await;
    });
}

/// A panic inside the engine (here CW's own check of a floor finalization that does not verify,
/// in marshal or Simplex) ends the runtime: the test's runner panics instead of running on.
#[test]
#[should_panic(expected = "floor finalization must verify")]
fn engine_task_panic_stops_the_runtime() {
    deterministic::Runner::default().start(|ctx| async move {
        let (mut running, oracle) = node(&ctx).await;
        running.synced = Some(crate::start::tests::finalization(5));
        let me = keys()[0].clone();
        let seed = (1..=4)
            .find(|&s| ValidatorKey::from(member_key(s).public_key()) == me)
            .unwrap();
        let _handle = engine(
            ctx.child("panics"),
            &running,
            member_key(seed),
            config(&ctx),
            network(&oracle, &me).await,
        )
        .await
        .unwrap();
        ctx.sleep(Duration::from_secs(60)).await;
    });
}
