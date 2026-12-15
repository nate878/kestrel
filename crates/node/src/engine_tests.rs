use super::*;
use crate::channels::{
    BACKFILL, CERTIFICATES, PROOFS, RESOLVER, SHARDS, TRANSACTIONS, VOTES, quota,
};
use crate::pool::Admission;
use crate::start::{self, start};
use crate::sync::serve::Serving;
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

/// The client channels; one simulated network carries both in these tests.
async fn clients(
    oracle: &Oracle<ValidatorKey, Ctx>,
    me: &ValidatorKey,
) -> Clients<simulated::Sender<ValidatorKey, Ctx>, simulated::Receiver<ValidatorKey>> {
    let control = oracle.control(me.clone());
    let register = async |id| -> Channel { control.register(id, quota(id)).await.unwrap() };
    Clients {
        transactions: register(TRANSACTIONS).await,
        proofs: register(PROOFS).await,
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
                clients(&oracle, &me).await,
                Serving::new(ctx.child("sync")),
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
            clients(&oracle, &me).await,
            Serving::new(ctx.child("sync")),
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
            clients(&oracle, &me).await,
            Serving::new(ctx.child("sync")),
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
            clients(&oracle, &me).await,
            Serving::new(ctx.child("sync")),
        )
        .await
        .unwrap();
        ctx.sleep(Duration::from_secs(60)).await;
    });
}

/// The engine serves the client channels (PS1; decision 0052): a client's transfer reaches the
/// pool, and a proof request is answered through marshal. Alone, the member finalizes nothing,
/// so marshal holds no finalization for the genesis tip: a request that needs the bundle is
/// `busy` (storage Y6), and one naming the genesis anchor is served.
#[test]
fn engine_serves_clients() {
    use commonware_p2p::{Recipients, Sender as _, simulated::Link};
    use commonware_utils::Probability;
    use kestrel_wallet::frame::{self, Digest, Kind, Query, Status};
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        let (me, client) = (keys()[0].clone(), keys()[1].clone());
        let link = Link {
            latency: Duration::from_millis(10),
            jitter: Duration::ZERO,
            success_rate: Probability::new(1, 1).unwrap(),
        };
        oracle
            .add_link(me.clone(), client.clone(), link.clone())
            .await
            .unwrap();
        oracle
            .add_link(client.clone(), me.clone(), link)
            .await
            .unwrap();
        let seed = (1..=4)
            .find(|&s| ValidatorKey::from(member_key(s).public_key()) == me)
            .unwrap();
        let config = config(&ctx);
        let admission = config.admission.clone();
        let _handle = engine(
            ctx.child("serving"),
            &running,
            member_key(seed),
            config,
            network(&oracle, &me).await,
            clients(&oracle, &me).await,
            Serving::new(ctx.child("sync")),
        )
        .await
        .unwrap();
        let mut peer = clients(&oracle, &client).await;
        let chain = Chain::of(&genesis(4, 1).encode()).unwrap();
        let tip = running.store.published().tip().header.digest;
        let tx = crate::clients::tests::transfer(&chain, 0, tip);
        peer.transactions
            .0
            .send(Recipients::One(me.clone()), tx.encode(), false);
        let account = kestrel_execution::state::Key::new(*tx.sender.hash());
        let request = |id, held| {
            frame::Request {
                id,
                held,
                query: Query::State {
                    account: account.clone(),
                },
            }
            .encode()
        };
        for (id, held) in [(1, Digest::from([0; 32])), (2, tip)] {
            peer.proofs
                .0
                .send(Recipients::One(me.clone()), request(id, held), false);
            let (_, reply) = peer.proofs.1.recv().await.unwrap();
            let reply = frame::Reply::decode(reply.as_ref(), Kind::State).unwrap();
            match id {
                1 => assert_eq!(reply.status, Status::Busy),
                _ => assert!(matches!(reply.status, Status::Proof { bundle: None, .. })),
            }
            ctx.sleep(Duration::from_millis(100)).await;
        }
        let pooled: Vec<_> = admission
            .lock()
            .await
            .candidates()
            .iter()
            .map(|t| t.id())
            .collect();
        assert_eq!(pooled, vec![tx.id()]);
    });
}

/// The engine serves the sync channel (storage Y6; decision 0053): another member's request
/// for a retained block, a state batch and pins round-trips over the simulated network. Alone,
/// the member finalizes nothing, so its offer gets no reply (Y6's `busy`).
#[test]
fn engine_serves_sync() {
    use crate::channels::SYNC;
    use crate::sync::key::{Blocks, Key, Pins};
    use commonware_codec::{DecodeExt as _, Encode as _};
    use commonware_p2p::simulated::Link;
    use commonware_storage::{
        merkle::Location,
        qmdb::sync::{Request, Source as _},
    };
    use commonware_utils::{NZU64, Probability};
    use kestrel_execution::state::FETCH_BATCH;
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        let (me, peer) = (keys()[0].clone(), keys()[1].clone());
        let link = Link {
            latency: Duration::from_millis(10),
            jitter: Duration::ZERO,
            success_rate: Probability::new(1, 1).unwrap(),
        };
        for (from, to) in [(&me, &peer), (&peer, &me)] {
            oracle
                .add_link(from.clone(), to.clone(), link.clone())
                .await
                .unwrap();
        }
        let sync_on = async |key: &ValidatorKey, name: &'static str| {
            let control = oracle.control(key.clone());
            let channel = control.register(SYNC, quota(SYNC)).await.unwrap();
            crate::sync::start(
                ctx.child(name),
                key.clone(),
                channel,
                oracle.manager(),
                control,
            )
        };
        let served = sync_on(&me, "served").await;
        let seed = (1..=4)
            .find(|&s| ValidatorKey::from(member_key(s).public_key()) == me)
            .unwrap();
        let _handle = engine(
            ctx.child("serving"),
            &running,
            member_key(seed),
            config(&ctx),
            network(&oracle, &me).await,
            clients(&oracle, &me).await,
            served.serving.clone(),
        )
        .await
        .unwrap();
        let asking: crate::sync::Sync<Ctx, EightCap, commonware_parallel::Sequential> =
            sync_on(&peer, "asking").await;

        let get = async |key: Key| {
            let mut request = asking.fetch.request(key).unwrap();
            let reply = request.next().await.unwrap();
            let value = reply.value.clone();
            reply.accept();
            value
        };
        let blocks = Blocks::decode(get(Key::Blocks { top: 0, count: 1 }).await).unwrap();
        let shared = running.store.shared();
        let genesis = shared.read().await.as_ref().unwrap().retained(0).await;
        assert_eq!(blocks.0, vec![genesis.unwrap().unwrap()]);

        let (_, offer) = shared.read().await.as_ref().unwrap().sync_offer();
        let request = Request::Operations {
            size: Location::new(offer.range.end),
            start: Location::new(offer.range.start),
            max_ops: NZU64!(FETCH_BATCH),
        };
        let direct = shared.read().await.as_ref().unwrap().serve(request).await;
        assert_eq!(get(Key::State(request)).await, direct.unwrap().0.encode());
        assert_eq!(Pins::decode(get(Key::Pins(0)).await).unwrap(), Pins(vec![]));

        let mut offer = asking.fetch.request(Key::Offer).unwrap();
        let busy = futures::future::select(
            Box::pin(offer.next()),
            Box::pin(ctx.sleep(Duration::from_secs(60))),
        );
        assert!(matches!(busy.await, futures::future::Either::Right(_)));
    });
}

/// The sync service's handle owns its resolver (decision 0053): aborting it stops the resolver,
/// a waiting request ends, and no new request is taken.
#[test]
fn sync_handle_owns_the_resolver() {
    use crate::channels::SYNC;
    use crate::sync::key::Key;
    deterministic::Runner::default().start(|ctx| async move {
        let (_running, oracle) = node(&ctx).await;
        // Aborted after the watcher ran, and before it was ever polled.
        for (n, settle) in [Duration::from_secs(1), Duration::ZERO]
            .into_iter()
            .enumerate()
        {
            let me = keys()[n].clone();
            let control = oracle.control(me.clone());
            let channel = control.register(SYNC, quota(SYNC)).await.unwrap();
            let sync: crate::sync::Sync<Ctx, EightCap, commonware_parallel::Sequential> =
                crate::sync::start(ctx.child("sync"), me, channel, oracle.manager(), control);
            let mut waiting = sync.fetch.request(Key::Offer).unwrap();
            if !settle.is_zero() {
                ctx.sleep(settle).await;
            }
            sync.handle.abort();
            ctx.sleep(Duration::from_millis(10)).await;
            let ended = futures::future::select(
                Box::pin(waiting.next()),
                Box::pin(ctx.sleep(Duration::from_secs(60))),
            );
            assert!(
                matches!(ended.await, futures::future::Either::Left((None, _))),
                "case {n}: the request still waits"
            );
            drop(waiting);
            assert!(sync.fetch.request(Key::Pins(0)).is_none(), "case {n}");
        }
    });
}
