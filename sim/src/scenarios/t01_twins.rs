//! T1 (W3, W5, V5, M3): Commonware's twins campaigns against Kestrel's scheme. The f
//! compromised members each run as two engines (twin halves) that share one key, and for the
//! scripted rounds the network splits honest members between the halves and the scenario picks
//! the leaders. After the prefix the network is synchronous. No safety violation is allowed,
//! and every honest member must finalize again after the prefix.
//!
//! Ported from CW's `twins_campaign` (`simplex/mod.rs:8693-9180`) onto this harness:
//! - honest members run the harness's node (B3 block store, vote ledger) and get a real
//!   resolver channel. Patch 3 removed routine certificate broadcasts, so a member the prefix
//!   left behind recovers through L3 and the resolver; CW's twins tests predate that and give
//!   every engine an inert resolver channel;
//! - twin halves keep CW's inert resolver channel; they are Byzantine machinery;
//! - links are the home profile.
//!
//! PR CI runs a few sampled cases per configuration; the nightly job runs the full campaign.

use std::collections::BTreeMap;
use std::time::Duration;

use commonware_codec::{Decode as _, DecodeExt as _};
use commonware_consensus::Monitor as _;
use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::elector::Elector as _;
use commonware_consensus::simplex::mocks::{application, relay, twins};
use commonware_consensus::simplex::types::{Certificate, Vote};
use commonware_consensus::types::View;
use commonware_cryptography::Sha256;
use commonware_cryptography::certificate::Verifier as _;
use commonware_p2p::Recipients;
use commonware_p2p::simulated::SplitOrigin;
use commonware_p2p::utils::mocks::inert_channel;
use commonware_runtime::{IoBuf, Runner as _, Spawner as _, Supervisor as _, deterministic};
use commonware_utils::ordered::Set;
use futures::future::join_all;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;
use rand::{SeedableRng as _, rngs::StdRng};
use std::sync::Arc;

use crate::committee::Validators;
use crate::harness::{EPOCH, check_run};
use crate::ledger::{D, Ledger};
use crate::network::{self, Home};
use crate::node::{self, Reporter, Timeouts, pinned_elector};

type TwinsElector = twins::Elector<node::Elector>;

struct Campaign {
    weights: &'static [u64],
    mode: twins::Mode,
    rounds: usize,
    max_cases: usize,
    /// Finalizations each honest member must report after the prefix.
    trailing: usize,
}

fn run_case(validators: &Validators, case: &twins::Case, trailing: usize, seed: u64) {
    let validators = Validators::new(&validators.weights, 0);
    let case = case.clone();
    let config = deterministic::Config::new()
        .with_seed(seed)
        .with_timeout(Some(Duration::from_secs(600)));
    deterministic::Runner::new(config).start(|context| async move {
        let n = validators.n();
        let keys: Arc<[ValidatorKey]> = validators.keys.clone().into();
        let participants: Set<ValidatorKey> = validators.keys.clone().try_into().expect("keys");
        let term =
            <node::Elector as commonware_consensus::simplex::elector::Config<Scheme>>::build(
                pinned_elector(),
                &participants,
            )
            .terms()
            .length();
        let scenario = case.scenario.clone();
        let elector = TwinsElector::new(pinned_elector(), &scenario, n);
        let prefix_end = View::new(scenario.rounds().len() as u64 * term.get());
        let codec = validators.scheme(0).certificate_codec_config();

        let oracle = network::start(&context, &validators.keys, &[]).await;
        Home::healthy(seed).apply(&oracle, &validators.keys).await;
        let relay: node::Relay = Arc::new(relay::Relay::new());
        let ledger = Ledger::<D>::default();
        ledger.observe_relay(&relay);
        let spec = |index: usize, node: usize| node::Spec {
            validators: &validators,
            index,
            node,
            elector: elector.clone(),
            epoch: EPOCH,
            timeouts: Timeouts::HOME,
            relay: relay.clone(),
            ledger: ledger.clone(),
            floor: None,
            certify_delay: Duration::ZERO,
            refuse: node::Refusal::default(),
            write_buffer: node::WRITE_BUFFER,
        };

        let mut honest_reporters: Vec<Reporter<TwinsElector>> = Vec::new();
        let mut honest_nodes = Vec::new();
        let mut twin_nodes = Vec::new();
        for index in 0..n {
            let channels = network::register(&oracle, &keys[index]).await;
            if !case.compromised.contains(&index) {
                let vote = ledger.watch(index, channels.vote, true);
                let node = node::start(
                    &context,
                    &oracle,
                    spec(index, index),
                    vote,
                    channels.certificate,
                    channels.resolver,
                );
                honest_reporters.push(node.reporter.clone());
                honest_nodes.push(node);
                continue;
            }

            // Twin halves: outbound messages go to the half's partition for the message's
            // view; inbound messages go to the half the scenario routes the sender to.
            let vote_forwarder = {
                let (keys, scenario) = (keys.clone(), scenario.clone());
                move |origin: SplitOrigin, _: &Recipients<ValidatorKey>, message: &IoBuf| {
                    let view = Vote::<Scheme, D>::decode(message.clone())
                        .expect("vote")
                        .view();
                    let (primary, secondary) = scenario.partitions(view, term, keys.as_ref());
                    Some(Recipients::Some(if origin == SplitOrigin::Primary {
                        primary
                    } else {
                        secondary
                    }))
                }
            };
            let certificate_forwarder = {
                let (keys, scenario) = (keys.clone(), scenario.clone());
                move |origin: SplitOrigin, _: &Recipients<ValidatorKey>, message: &IoBuf| {
                    let view = Certificate::<Scheme, D>::decode_cfg(message.clone(), &codec)
                        .expect("certificate")
                        .view();
                    let (primary, secondary) = scenario.partitions(view, term, keys.as_ref());
                    Some(Recipients::Some(if origin == SplitOrigin::Primary {
                        primary
                    } else {
                        secondary
                    }))
                }
            };
            let vote_router = {
                let (keys, scenario) = (keys.clone(), scenario.clone());
                move |(sender, message): &(ValidatorKey, IoBuf)| {
                    let view = Vote::<Scheme, D>::decode(message.clone())
                        .expect("vote")
                        .view();
                    scenario.route(view, term, sender, keys.as_ref())
                }
            };
            let certificate_router = {
                let (keys, scenario) = (keys.clone(), scenario.clone());
                move |(sender, message): &(ValidatorKey, IoBuf)| {
                    let view = Certificate::<Scheme, D>::decode_cfg(message.clone(), &codec)
                        .expect("certificate")
                        .view();
                    scenario.route(view, term, sender, keys.as_ref())
                }
            };
            let (vote_tx, vote_rx) = channels.vote;
            let (certificate_tx, certificate_rx) = channels.certificate;
            let (vote_tx_a, vote_tx_b) = vote_tx.split_with(vote_forwarder);
            let (vote_rx_a, vote_rx_b) =
                vote_rx.split_with(context.child("twin_votes"), vote_router);
            let (certificate_tx_a, certificate_tx_b) =
                certificate_tx.split_with(certificate_forwarder);
            let (certificate_rx_a, certificate_rx_b) =
                certificate_rx.split_with(context.child("twin_certificates"), certificate_router);
            for (half, vote, certificate) in [
                (
                    0,
                    (vote_tx_a, vote_rx_a),
                    (certificate_tx_a, certificate_rx_a),
                ),
                (
                    1,
                    (vote_tx_b, vote_rx_b),
                    (certificate_tx_b, certificate_rx_b),
                ),
            ] {
                let id = 100 + 2 * index + half;
                let node = node::start(
                    &context,
                    &oracle,
                    spec(index, id),
                    vote,
                    certificate,
                    inert_channel(keys.as_ref()),
                );
                twin_nodes.push(node);
            }
        }

        // Liveness: every honest member finalizes `trailing` views after the prefix.
        let mut waits = Vec::new();
        for reporter in &honest_reporters {
            let mut reporter = reporter.clone();
            let (_, mut monitor) = reporter.subscribe().await;
            waits.push(context.child("finalizer").spawn(move |_| async move {
                let mut count = 0;
                while count < trailing {
                    if monitor.recv().await.expect("reporter closed") > prefix_end {
                        count += 1;
                    }
                }
            }));
        }
        join_all(waits).await;

        // Every honest engine is still running. Safety, D4, B3 and no invalid activity (CW's
        // `assert_no_invalid`) over the honest members, whose node IDs are their member
        // indices (twin halves are 100 and up); evidence and blocks only against twins.
        for node in &mut honest_nodes {
            assert!(!node.stopped(), "an honest engine stopped");
        }
        let honest = |i: usize| i < n && !case.compromised.contains(&i);
        let roots = BTreeMap::from([(application::genesis::<Sha256>(EPOCH), View::zero())]);
        check_run(honest_reporters.iter(), &ledger, honest, &roots);
        let twin_keys: Vec<_> = case.compromised.iter().map(|&i| keys[i].clone()).collect();
        for reporter in &honest_reporters {
            for faulter in reporter.faults.lock().keys() {
                assert!(
                    twin_keys.contains(faulter),
                    "evidence against an honest member"
                );
            }
        }
        for (_, blocked) in oracle.blocked().await.expect("blocked") {
            assert!(twin_keys.contains(&blocked), "an honest member was blocked");
        }
    });
}

fn campaign(c: Campaign, seed: u64) {
    let validators = Validators::new(c.weights, 0);
    let mut rng = StdRng::seed_from_u64(seed);
    let cases = twins::cases(
        &mut rng,
        twins::Framework {
            participants: validators.n(),
            faults: validators.f(),
            rounds: c.rounds,
            mode: c.mode,
            max_cases: c.max_cases,
        },
    );
    assert!(!cases.is_empty());
    for (i, case) in cases.iter().enumerate() {
        assert_eq!(case.compromised.len(), validators.f());
        assert!(
            3 * validators.weight_of(case.compromised.iter().copied())
                < u128::from(validators.committee().total()),
            "the twins hold under one-third of the weight"
        );
        run_case(&validators, case, c.trailing, seed + i as u64);
    }
}

const N4_EQUAL: &[u64] = &[1, 1, 1, 1];
/// W = 7, top-1 = 2, 3 × 2 = 6 < 7.
const N4_SKEWED: &[u64] = &[2, 2, 2, 1];
const N7_EQUAL: &[u64] = &[1, 1, 1, 1, 1, 1, 1];
/// W = 25, top-2 = 8, 3 × 8 = 24 < 25.
const N7_SKEWED: &[u64] = &[4, 4, 4, 4, 3, 3, 3];

fn sampled(weights: &'static [u64], max_cases: usize) -> Campaign {
    Campaign {
        weights,
        mode: twins::Mode::Sampled,
        rounds: 3,
        max_cases,
        trailing: 10,
    }
}

#[test]
fn t1_twins_n4_equal() {
    campaign(sampled(N4_EQUAL, 4), 0x7101);
}

#[test]
fn t1_twins_n4_skewed() {
    campaign(sampled(N4_SKEWED, 4), 0x7102);
}

#[test]
fn t1_twins_n7_equal() {
    campaign(sampled(N7_EQUAL, 4), 0x7103);
}

#[test]
fn t1_twins_n7_skewed() {
    campaign(sampled(N7_SKEWED, 4), 0x7104);
}

/// The full campaign (CW's sizes: 20 sampled and 20 sustained cases per configuration).
/// Nightly: `cargo nextest run -p kestrel-sim --run-ignored only t1_`.
#[test]
#[ignore = "long; runs nightly"]
fn t1_twins_full_campaign() {
    for (i, weights) in [N4_EQUAL, N4_SKEWED, N7_EQUAL, N7_SKEWED]
        .into_iter()
        .enumerate()
    {
        for mode in [twins::Mode::Sampled, twins::Mode::Sustained] {
            let c = Campaign {
                mode,
                ..sampled(weights, 20)
            };
            campaign(c, 0x7200 + i as u64);
        }
    }
}
