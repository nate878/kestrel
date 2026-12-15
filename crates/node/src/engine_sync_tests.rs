//! The sync channel through a running engine (decision 0053): serving, the handle that owns
//! the resolver, and the state sync's source over the resolver (D-1).

use super::tests::{Ctx, clients, config, keys, member_key, network, node};
use super::*;
use crate::channels::{SYNC, quota};
use crate::sync::progress::Progress;
use crate::sync::source::{StateSource, Unanswered};
use bytes::Bytes;
use commonware_codec::EncodeSize as _;
use commonware_p2p::simulated::{Link, Oracle};
use commonware_resolver::p2p::{self, Producer};
use commonware_runtime::{Runner as _, deterministic};
use commonware_storage::{
    merkle::Location,
    qmdb::sync::{Request, Response, Source as _},
    translator::EightCap,
};
use commonware_utils::channel::oneshot;
use commonware_utils::{NZDuration, NZU64, NZUsize, Probability};
use kestrel_execution::state::{FETCH_BATCH, Family};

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

        let (_, offer) = shared
            .read()
            .await
            .as_ref()
            .unwrap()
            .sync_offer()
            .await
            .unwrap();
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

/// A sync member and its serving engine, as `engine_serves_sync` sets them up: `keys()[0]`
/// serves the running node's store; the returned asking member is `keys()[asker]`.
async fn served_and_asking(
    ctx: &Ctx,
    running: &Running<Ctx, EightCap, commonware_parallel::Sequential>,
    oracle: &Oracle<ValidatorKey, Ctx>,
    asker: usize,
) -> (
    crate::sync::Sync<Ctx, EightCap, commonware_parallel::Sequential>,
    crate::sync::Sync<Ctx, EightCap, commonware_parallel::Sequential>,
    Handle<Stop>,
) {
    let me = keys()[0].clone();
    let peer = keys()[asker].clone();
    link(oracle, &me, &peer).await;
    let served = sync_on(ctx, oracle, &me, "served").await;
    let seed = (1..=4)
        .find(|&s| ValidatorKey::from(member_key(s).public_key()) == me)
        .unwrap();
    let handle = engine(
        ctx.child("serving"),
        running,
        member_key(seed),
        config(ctx),
        network(oracle, &me).await,
        clients(oracle, &me).await,
        served.serving.clone(),
    )
    .await
    .unwrap();
    let asking = sync_on(ctx, oracle, &peer, "asking").await;
    (served, asking, handle)
}

async fn link(oracle: &Oracle<ValidatorKey, Ctx>, a: &ValidatorKey, b: &ValidatorKey) {
    let link = Link {
        latency: Duration::from_millis(10),
        jitter: Duration::ZERO,
        success_rate: Probability::new(1, 1).unwrap(),
    };
    for (from, to) in [(a, b), (b, a)] {
        oracle
            .add_link(from.clone(), to.clone(), link.clone())
            .await
            .unwrap();
    }
}

async fn sync_on(
    ctx: &Ctx,
    oracle: &Oracle<ValidatorKey, Ctx>,
    key: &ValidatorKey,
    name: &'static str,
) -> crate::sync::Sync<Ctx, EightCap, commonware_parallel::Sequential> {
    let control = oracle.control(key.clone());
    let channel = control.register(SYNC, quota(SYNC)).await.unwrap();
    crate::sync::start(
        ctx.child(name),
        key.clone(),
        channel,
        oracle.manager(),
        control,
    )
}

/// The first operations request of the running node's offer.
async fn first_request(
    running: &Running<Ctx, EightCap, commonware_parallel::Sequential>,
) -> Request<Family> {
    let shared = running.store.shared();
    let (_, offer) = shared
        .read()
        .await
        .as_ref()
        .unwrap()
        .sync_offer()
        .await
        .unwrap();
    Request::Operations {
        size: Location::new(offer.range.end),
        start: Location::new(offer.range.start),
        max_ops: NZU64!(FETCH_BATCH),
    }
}

/// D-1: the state sync's source over the resolver answers as the serving store does, and an
/// accepted reply advances the progress metrics; a request already waiting is refused.
#[test]
fn state_source_over_the_resolver() {
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        let (_served, asking, _handle) = served_and_asking(&ctx, &running, &oracle, 1).await;
        let request = first_request(&running).await;
        let shared = running.store.shared();
        let direct = shared.read().await.as_ref().unwrap().serve(request).await;
        let (direct, _) = direct.unwrap();
        let progress = Progress::new(&ctx.child("progress"));
        let source = StateSource::new(ctx.child("source"), asking.fetch.clone(), progress.clone());
        let (response, feedback) = source.serve(request).await.unwrap();
        assert_eq!(response.encode(), direct.encode());
        assert_eq!(
            source.serve(request).await.err(),
            Some(Unanswered::Busy),
            "one request per key at a time"
        );
        assert_eq!(
            progress.read(),
            (0, 0, 0),
            "nothing counts before the verdict"
        );
        feedback.unwrap().accept();
        ctx.sleep(Duration::from_millis(1)).await;
        let (operations, bytes, last) = progress.read();
        let Response::Operations {
            operations: ops, ..
        } = &direct
        else {
            unreachable!("an operations response")
        };
        assert_eq!(operations, ops.len() as u64);
        assert_eq!(bytes, direct.encode_size() as u64);
        assert!(last > 0);
    });
}

/// D-1: a reply CW's sync engine rejects blocks its peer, and the key is asked of another,
/// whose reply is the next candidate; one that does not decode is refused before the engine
/// sees it. Progress counts the accepted reply only.
#[test]
fn refused_reply_blocks_the_peer() {
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        let request = first_request(&running).await;
        let shared = running.store.shared();
        let (honest, _) = shared
            .read()
            .await
            .as_ref()
            .unwrap()
            .serve(request)
            .await
            .unwrap();
        // Two faulty members, linked to the asker one at a time: the first answers bytes that do
        // not decode, the second a valid encoding with two operations swapped.
        let asker = keys()[3].clone();
        let mut tampered = honest.clone();
        let Response::Operations { operations, .. } = &mut tampered else {
            unreachable!("an operations response")
        };
        let last = operations.len() - 1;
        operations.swap(0, last);
        let answers = [Bytes::from_static(&[0xff; 8]), tampered.encode()];
        // Each engine runs while its mailbox is held.
        let mut mailboxes = Vec::with_capacity(2);
        for (n, answer) in answers.iter().enumerate() {
            let faulty = keys()[1 + n].clone();
            let control = oracle.control(faulty.clone());
            let (sender, receiver) = control.register(SYNC, quota(SYNC)).await.unwrap();
            let (engine, mailbox) = p2p::Engine::new(
                ctx.child("faulty").with_attribute("n", n),
                p2p::Config {
                    peer_provider: oracle.manager(),
                    blocker: control,
                    consumer: crate::sync::fetch::Routes::default(),
                    producer: Answer(answer.clone()),
                    mailbox_size: NZUsize!(16),
                    me: Some(faulty),
                    fetch_timeout: NZDuration!(Duration::from_secs(10)),
                    fetch_retry_delay: Duration::from_millis(250),
                    priority_requests: false,
                    priority_responses: false,
                },
            );
            drop(engine.start((sender, receiver)));
            mailboxes.push(mailbox);
        }
        let asking = sync_on(&ctx, &oracle, &asker, "asking").await;
        let progress = Progress::new(&ctx.child("progress"));
        let source = StateSource::new(ctx.child("source"), asking.fetch.clone(), progress.clone());
        let asked = ctx
            .child("ask")
            .spawn(move |_| async move { source.serve(request).await.map_err(|e| e.to_string()) });
        link(&oracle, &keys()[1], &asker).await;
        let blocked = async |n: usize| {
            for _ in 0..600 {
                let blocked = oracle.blocked().await.unwrap();
                if blocked.contains(&(asker.clone(), keys()[n].clone())) {
                    return;
                }
                ctx.sleep(Duration::from_millis(100)).await;
            }
            unreachable!("member {n} was never blocked");
        };
        blocked(1).await;
        link(&oracle, &keys()[2], &asker).await;
        let (mut response, mut feedback) = asked.await.unwrap().unwrap();
        assert_eq!(response.encode(), tampered.encode());
        // The honest member serves once the tampered reply is in hand.
        let me = keys()[0].clone();
        let seed = (1..=4)
            .find(|&s| ValidatorKey::from(member_key(s).public_key()) == me)
            .unwrap();
        link(&oracle, &me, &asker).await;
        let served = sync_on(&ctx, &oracle, &me, "served").await;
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
        while response.encode() != honest.encode() {
            let next = futures::future::select(
                Box::pin(feedback.unwrap().reject()),
                Box::pin(ctx.sleep(Duration::from_secs(60))),
            );
            (response, feedback) = match next.await {
                futures::future::Either::Left((Some((next, judged)), _)) => (next, Some(judged)),
                _ => unreachable!("another member answers within 60 s"),
            };
        }
        feedback.unwrap().accept();
        blocked(2).await;
        ctx.sleep(Duration::from_millis(1)).await;
        let all = oracle.blocked().await.unwrap();
        assert!(!all.contains(&(asker.clone(), me.clone())), "{all:?}");
        assert_eq!(progress.read().1, honest.encode_size() as u64);
    });
}

/// A producer that answers every key with the same bytes.
#[derive(Clone)]
struct Answer(Bytes);

impl Producer for Answer {
    type Key = crate::sync::key::Key;

    fn produce(&mut self, _: Self::Key) -> oneshot::Receiver<Bytes> {
        let (sender, receiver) = oneshot::channel();
        let _ = sender.send(self.0.clone());
        receiver
    }
}

/// D-5: an offer reply that does not decode, or whose finalization does not verify under the
/// genesis committee, is refused (its peer blocked); neither is corruption.
#[test]
fn offer_finalization_must_verify() {
    use crate::sync::begin::checked_tip;
    use crate::sync::key::Tip;
    use kestrel_consensus::finalization::finalized_block;
    use kestrel_consensus::scheme::CommitteeVerifier;
    use kestrel_execution::store::testing::finalization;
    use kestrel_execution::store::testing_chain::genesis;
    deterministic::Runner::default().start(|mut ctx| async move {
        let (running, _oracle) = node(&ctx).await;
        let committee = kestrel_execution::genesis::admit(&genesis(4, 1)).unwrap();
        let verifier = CommitteeVerifier::new(&running.chain_id, committee.committee());
        assert!(checked_tip(Bytes::from_static(&[0; 8]), &verifier, &mut ctx).is_none());
        let shared = running.store.shared();
        let (x, offer) = shared
            .read()
            .await
            .as_ref()
            .unwrap()
            .sync_offer()
            .await
            .unwrap();
        let retained = shared
            .read()
            .await
            .as_ref()
            .unwrap()
            .retained(x.height)
            .await;
        // A finalization naming the header, whose signatures are not the committee's.
        let tip = Tip {
            header: retained.unwrap().unwrap().header,
            offer,
            finalization: finalization(&x.digest),
        };
        assert_eq!(finalized_block(&tip.finalization), Some(x.digest));
        assert!(checked_tip(tip.encode(), &verifier, &mut ctx).is_none());
    });
}

/// D-9: a syncing start whose peers never answer stops with the sync error once 10 minutes
/// pass without a valid reply; it does not wait forever.
#[test]
fn sync_start_without_answers_stops() {
    use crate::start::Stop;
    use crate::sync::begin::{SYNC_STALL, join};
    use kestrel_execution::store::testing::layout;
    use kestrel_execution::store::testing_chain::genesis;
    deterministic::Runner::default().start(|ctx| async move {
        let (running, oracle) = node(&ctx).await;
        // Linked to no one: every request times out and is asked again.
        let lost = sync_on(&ctx, &oracle, &keys()[3], "lost").await;
        let g = genesis(4, 1).encode().to_vec();
        let started = ctx.current();
        let layout = layout("lost");
        let joined = futures::future::select(
            Box::pin(join(
                ctx.child("join"),
                &layout,
                &running.chain_id,
                &g,
                &lost.fetch,
            )),
            Box::pin(ctx.sleep(SYNC_STALL + Duration::from_secs(60))),
        );
        let futures::future::Either::Left((Err(Stop::Sync(why)), _)) = joined.await else {
            unreachable!("the syncing start did not stop")
        };
        assert!(why.contains("10 minutes"), "{why}");
        let waited = ctx.current().duration_since(started).unwrap();
        assert!(waited >= SYNC_STALL, "{waited:?}");
    });
}

/// D-9: only real progress restarts the deadline. A peer that keeps resending the same valid
/// offer and pins (each accepted once) still lets it expire, 10 minutes after the first.
#[test]
fn repeated_offers_and_pins_do_not_reset_the_deadline() {
    use crate::sync::begin::{SYNC_STALL, stalled};
    deterministic::Runner::default().start(|ctx| async move {
        let progress = Progress::new(&ctx.child("progress"));
        let resend = progress.clone();
        let _peer = ctx.child("peer").spawn(move |ctx| async move {
            loop {
                ctx.sleep(Duration::from_secs(30)).await;
                resend.offer(ctx.current());
                resend.pins(ctx.current());
            }
        });
        let started = ctx.current();
        let watched = futures::future::select(
            Box::pin(stalled(&ctx, progress.subscribe())),
            Box::pin(ctx.sleep(SYNC_STALL * 2)),
        );
        assert!(
            matches!(watched.await, futures::future::Either::Left(_)),
            "the deadline never expired"
        );
        let waited = ctx.current().duration_since(started).unwrap();
        let due = SYNC_STALL + Duration::from_secs(30);
        assert!(
            waited >= due && waited < due + Duration::from_secs(1),
            "{waited:?}"
        );
    });
}

/// D-9: new state operations and newly written blocks each restart the deadline, and the
/// metrics count every kind of progress.
#[test]
fn real_progress_resets_the_deadline() {
    use crate::sync::begin::{SYNC_STALL, stalled};
    deterministic::Runner::default().start(|ctx| async move {
        let progress = Progress::new(&ctx.child("progress"));
        let feed = progress.clone();
        let _peer = ctx.child("peer").spawn(move |ctx| async move {
            for n in 0..6 {
                ctx.sleep(SYNC_STALL / 2).await;
                if n % 2 == 0 {
                    feed.state(ctx.current(), 129, 1_000);
                } else {
                    feed.blocks(ctx.current(), 256, 2_000);
                }
            }
        });
        let started = ctx.current();
        stalled(&ctx, progress.subscribe()).await;
        let waited = ctx.current().duration_since(started).unwrap();
        // Progress every 5 minutes for 30 minutes, then 10 quiet minutes.
        let due = SYNC_STALL * 4;
        assert!(
            waited >= due && waited < due + Duration::from_secs(1),
            "{waited:?}"
        );
        let (operations, bytes, last) = progress.read();
        assert_eq!((operations, bytes), (3 * 129, 3 * 1_000 + 3 * 2_000));
        assert_eq!(progress.blocks_written(), 3 * 256);
        assert!(last > 0);
    });
}
