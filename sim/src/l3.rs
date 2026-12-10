//! The L3 recovery checks (consensus spec "L3 recovery checks"): what a lagging node did in a
//! run, read from Patch 5's test-only logs, the node's own reports and its metrics; and the
//! comparison of a run with L3 on against the same seed with L3 off.
//!
//! Patch 5's logs and switch are per thread. The deterministic runtime runs every task of a
//! run on the thread that starts it, so a test sees only its own run's entries.

use std::collections::BTreeMap;
use std::time::Duration;

use commonware_codec::Encode as _;
use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::kestrel_test::{self, Recovery, Stall};
use commonware_consensus::simplex::types::Certificate;
use commonware_consensus::types::{View, ViewDelta};
use commonware_runtime::telemetry::metrics::metric_samples;
use commonware_runtime::{Clock as _, Metrics as _};
use kestrel_consensus::scheme::Scheme;

use crate::harness::Sim;
use crate::ledger::D;

/// The kind of certificate that moved a node on (the counter's `kind` label).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Notarization,
    Nullification,
    Finalization,
}

impl Kind {
    pub fn of(certificate: &Certificate<Scheme, D>) -> Self {
        match certificate {
            Certificate::Notarization(_) => Self::Notarization,
            Certificate::Nullification(_) => Self::Nullification,
            Certificate::Finalization(_) => Self::Finalization,
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Notarization => "notarization",
            Self::Nullification => "nullification",
            Self::Finalization => "finalization",
        }
    }

    const ALL: [Self; 3] = [Self::Notarization, Self::Nullification, Self::Finalization];
}

/// Runs `f` with L3 on, or off through Patch 5's test-only switch. Either way it starts from
/// empty logs.
pub fn with_l3<R>(on: bool, f: impl FnOnce() -> R) -> R {
    let _ = drain();
    if on {
        f()
    } else {
        kestrel_test::with_l3_off(f)
    }
}

/// Every stall and counted recovery logged on this thread since the last call.
pub fn drain() -> (Vec<Stall>, Vec<Recovery>) {
    (kestrel_test::take_stalls(), kestrel_test::take_recoveries())
}

/// Whether `certificate`, reported by a node's voter (`certified` for a notarization reported
/// as certified), moves a node in `view` on: a nullification or finalization at or above it, or
/// a certified notarization at or above it.
fn moves_on(certificate: &Certificate<Scheme, D>, certified: bool, view: View) -> bool {
    certificate.view() >= view
        && match certificate {
            Certificate::Notarization(_) => certified,
            Certificate::Nullification(_) | Certificate::Finalization(_) => true,
        }
}

/// The certificate `node`'s voter used to leave `view`: the first it reported that moves a
/// node in `view` on. None if it never left.
pub fn left_by(sim: &Sim, node: usize, view: View) -> Option<Certificate<Scheme, D>> {
    sim.ledger
        .certificates_of(node)
        .into_iter()
        .find(|(c, certified)| moves_on(c, *certified, view))
        .map(|(c, _)| c)
}

/// Correlates each of `node`'s counted recoveries with the certificate its voter used to leave
/// the stalled view: they must be the same certificate, byte for byte. Returns each stalled
/// view with the kind that moved the voter, in order, and a description of every recovery that
/// did not move the voter.
pub fn correlate(
    sim: &Sim,
    node: usize,
    recoveries: &[Recovery],
) -> (Vec<(View, Kind)>, Vec<String>) {
    let mut kinds = Vec::new();
    let mut uncorrelated = Vec::new();
    for r in recoveries.iter().filter(|r| r.signer == Some(signer(node))) {
        let stalled = View::new(r.stalled);
        match left_by(sim, node, stalled) {
            Some(used) if used.encode().as_ref() == r.certificate.as_slice() => {
                kinds.push((stalled, Kind::of(&used)));
            }
            used => uncorrelated.push(format!(
                "stalled in {stalled}: the voter left by {:?}, not the reply counted for its ask",
                used.map(|c| (Kind::of(&c), c.view()))
            )),
        }
    }
    (kinds, uncorrelated)
}

/// `kestrel_l3_recovered_total{kind}` of `node`'s resolver.
pub fn counted(sim: &Sim, node: usize) -> BTreeMap<Kind, u64> {
    let encoded = sim.context.encode();
    let node_label = format!("node=\"{node}\"");
    Kind::ALL
        .into_iter()
        .map(|kind| {
            let kind_label = format!("kind=\"{}\"", kind.label());
            let value = metric_samples(&encoded, "kestrel_l3_recovered_total")
                .filter(|(labels, _)| labels.contains(&node_label) && labels.contains(&kind_label))
                .map(|(_, value)| value.parse::<u64>().expect("counter value"))
                .sum();
            (kind, value)
        })
        .collect()
}

fn signer(node: usize) -> u32 {
    u32::try_from(node).expect("member index")
}

/// What a lagging node did in one run, from its first stall at or above some view on.
#[derive(Debug)]
pub struct Lagging {
    /// The first view it reported stalled at or above the given view; None if it never stalled.
    pub stall: Option<View>,
    /// Whether it sent a vote in a view above that stall.
    pub left: bool,
    /// Each stalled view a counted recovery moved its voter out of, with the kind, in order.
    pub kinds: Vec<(View, Kind)>,
    /// Counted recoveries that did not move its voter.
    pub uncorrelated: Vec<String>,
    /// Its counter, by kind.
    pub counted: BTreeMap<Kind, u64>,
}

/// Reads what `node` did, from its first stall at or above `from`. Drains the logs.
pub fn lagging(sim: &Sim, node: usize, from: View) -> Lagging {
    let (stalls, recoveries) = drain();
    let stall = stalls
        .iter()
        .find(|s| s.signer == Some(signer(node)) && s.view >= from.get())
        .map(|s| View::new(s.view));
    let left = stall.is_some_and(|stall| sim.voted_view(node) > stall);
    let (kinds, uncorrelated) = correlate(sim, node, &recoveries);
    Lagging {
        stall,
        left,
        kinds,
        uncorrelated,
        counted: counted(sim, node),
    }
}

/// The three assertions of an L3 recovery check (consensus spec), from the run with L3 on and
/// the run on the same seed with L3 off:
/// 1. with L3 the node leaves its stalled view and votes again;
/// 2. the certificate that moved it is the one counted for its stalled ask, of `kind`, and
///    every reply counted for it moved its voter;
/// 3. with L3 off it never leaves that view.
pub fn assert_recovery(on: &Lagging, off: &Lagging, kind: Kind) {
    let stall = on.stall.expect("with L3 on, the node stalled");
    assert_eq!(off.stall, Some(stall), "same seed, same stalled view");
    assert!(on.left, "with L3 on, it never left view {stall}");
    assert!(
        on.uncorrelated.is_empty(),
        "replies that did not move the voter: {:?}",
        on.uncorrelated
    );
    let moved = on.kinds.iter().find(|(view, _)| *view == stall);
    assert_eq!(
        moved.map(|(_, k)| *k),
        Some(kind),
        "the counted certificate that moved it out of view {stall}"
    );
    assert!(on.counted[&kind] >= 1, "counter: {:?}", on.counted);
    assert!(!off.left, "with L3 off, it left view {stall}");
    assert!(
        off.kinds.is_empty() && off.counted.values().all(|v| *v == 0),
        "with L3 off, recoveries were counted: {off:?}"
    );
}

/// Holds `lag` in exactly `view` (call before starting the nodes): every vote to it at `view`
/// or above is dropped, and every certificate-channel message to it. By nullification, every
/// node also refuses certification from `view` on, so no finalization or certified
/// notarization at or above it exists and peers can only answer with its nullification.
pub fn hold(sim: &Sim, lag: usize, view: View, kind: Kind) {
    let inbound = &sim.inbound[lag];
    inbound.drop_certificates(true);
    inbound.drop_votes(move |_, vote| vote.view() >= view);
    if kind == Kind::Nullification {
        sim.refuse.from(view);
    }
}

/// Waits until every other member has voted past `view` + 3, so `lag` drops their live votes
/// (sufficiently behind, L3), then lets votes through again. Certificate-channel messages stay
/// dropped.
pub async fn release_behind(sim: &Sim, lag: usize, view: View) {
    let ahead = view.saturating_add(ViewDelta::new(6));
    let peers: Vec<usize> = (0..sim.validators.n()).filter(|&i| i != lag).collect();
    sim.wait(Duration::from_secs(60), "peers ahead", |sim| {
        peers.iter().all(|&i| sim.voted_view(i) >= ahead)
    })
    .await;
    sim.inbound[lag].pass_votes();
}

/// Runs for `WINDOW`, lifting the certification refusal once `lag` has voted past `view`.
pub async fn settle(sim: &Sim, lag: usize, view: View) {
    let step = Duration::from_millis(100);
    let mut waited = Duration::ZERO;
    while waited < WINDOW {
        if sim.voted_view(lag) > view {
            sim.refuse.lift();
        }
        sim.context.sleep(step).await;
        waited += step;
    }
    sim.refuse.lift();
}

/// How long a check watches the lagging node once it is behind: with L3 it recovers in a few
/// seconds; with L3 off it must not leave its view in all that time.
pub const WINDOW: Duration = Duration::from_secs(30);
