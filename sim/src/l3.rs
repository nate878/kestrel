//! The L3 recovery checks (consensus spec "L3 recovery checks"): what a lagging node did in a
//! run, read from Patch 5's ordered trace and the node's metrics, and the comparison of a run
//! with L3 on against the same seed with L3 off.
//!
//! Patch 5's hooks are per thread and capture only inside [with_l3]. The deterministic runtime
//! runs every task of a run on the thread that starts it, so a test sees only its own run.

use std::collections::BTreeMap;
use std::time::Duration;

use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::kestrel_test::{self, Event};
use commonware_consensus::types::{View, ViewDelta};
use commonware_runtime::telemetry::metrics::metric_samples;
use commonware_runtime::{Clock as _, Metrics as _};

use crate::harness::Sim;

/// The kind of certificate that moved a node on (the counter's `kind` label).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Notarization,
    Nullification,
    Finalization,
}

impl Kind {
    pub fn label(self) -> &'static str {
        match self {
            Self::Notarization => "notarization",
            Self::Nullification => "nullification",
            Self::Finalization => "finalization",
        }
    }

    fn of(label: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|kind| kind.label() == label)
    }

    const ALL: [Self; 3] = [Self::Notarization, Self::Nullification, Self::Finalization];
}

/// Runs `f` with Patch 5's hooks capturing, and L3 on or off (Patch 5's test-only switch).
pub fn with_l3<R>(on: bool, f: impl FnOnce() -> R) -> R {
    kestrel_test::capture(on, f)
}

/// The trace of a run, accumulated from Patch 5's capped log.
#[derive(Debug, Default)]
pub struct Log {
    pub events: Vec<Event>,
}

impl Log {
    /// Appends everything logged since the last pull. Patch 5's log is capped; a run that
    /// overflowed it cannot be judged.
    pub fn pull(&mut self) {
        let trace = kestrel_test::take_trace();
        assert_eq!(trace.dropped, 0, "Patch 5's log overflowed");
        self.events.extend(trace.events);
    }
}

pub fn signer(node: usize) -> u32 {
    u32::try_from(node).expect("member index")
}

/// How a node left the first view it reported stalled at or above some view.
#[derive(Debug, PartialEq, Eq)]
pub struct Exit {
    /// The first view it reported stalled at or above the given view; None if it never did.
    pub stall: Option<View>,
    /// Its first view transition out of that view after the report: from and to.
    pub left: Option<(View, View)>,
    /// The kind of the counted stalled-ask reply that caused that transition, if one did: a
    /// reply counted for an ask at that view, before the transition and in the same
    /// incarnation, whose message the voter was applying when it moved.
    pub credited: Option<Kind>,
}

/// Reads `signer`'s exit from its first stall at or above `from` in `events`.
pub fn exit(events: &[Event], signer: u32, from: View) -> Exit {
    let first = events
        .iter()
        .enumerate()
        .find_map(|(i, event)| match event {
            Event::Stalled { signer: s, view } if *s == signer && *view >= from.get() => {
                Some((i, *view))
            }
            _ => None,
        });
    let Some((at, stall)) = first else {
        return Exit {
            stall: None,
            left: None,
            credited: None,
        };
    };
    let moved = events
        .iter()
        .enumerate()
        .skip(at + 1)
        .find_map(|(i, event)| match event {
            Event::Moved {
                signer: s,
                from,
                to,
                reply,
            } if *s == signer && *from <= stall && *to > stall => Some((i, *from, *to, *reply)),
            _ => None,
        });
    let credited = moved.and_then(|(i, _, _, reply)| {
        let reply = reply?;
        let counted = events[..i].iter().rposition(|event| {
            matches!(event, Event::Counted { signer: s, reply: r, stalled, .. }
                if *s == signer && *r == reply && *stalled == stall)
        })?;
        let restarted = events[counted..i]
            .iter()
            .any(|event| matches!(event, Event::Started { signer: s } if *s == signer));
        match &events[counted] {
            Event::Counted { kind, .. } if !restarted => Kind::of(kind),
            _ => None,
        }
    });
    Exit {
        stall: Some(View::new(stall)),
        left: moved.map(|(_, from, to, _)| (View::new(from), View::new(to))),
        credited,
    }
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

/// What a lagging node did in one run.
#[derive(Debug)]
pub struct Lagging {
    pub exit: Exit,
    /// Replies counted for its stalled asks, in the trace.
    pub replies: usize,
    /// Its counter, by kind.
    pub counted: BTreeMap<Kind, u64>,
}

/// Reads what `node` did in `log`, from its first stall at or above `from`.
pub fn lagging(sim: &Sim, log: &mut Log, node: usize, from: View) -> Lagging {
    log.pull();
    let signer = signer(node);
    Lagging {
        exit: exit(&log.events, signer, from),
        replies: log
            .events
            .iter()
            .filter(|e| matches!(e, Event::Counted { signer: s, .. } if *s == signer))
            .count(),
        counted: counted(sim, node),
    }
}

/// The three assertions of an L3 recovery check (consensus spec), from the run with L3 on and
/// the run on the same seed with L3 off:
/// 1. with L3 the node leaves its stalled view;
/// 2. a reply counted for its stalled ask, of `kind`, caused that transition;
/// 3. with L3 off it makes no transition out of that view in the window after the stall.
pub fn assert_recovery(on: &Lagging, off: &Lagging, kind: Kind) {
    let stall = on.exit.stall.expect("with L3 on, the node stalled");
    assert_eq!(off.exit.stall, Some(stall), "same seed, same stalled view");
    assert!(
        on.exit.left.is_some(),
        "with L3 on, it never left view {stall}"
    );
    assert_eq!(
        on.exit.credited,
        Some(kind),
        "the counted reply that moved it out of view {stall}: {on:?}"
    );
    assert!(on.counted[&kind] >= 1, "counter: {:?}", on.counted);
    assert_eq!(off.exit.left, None, "with L3 off, it left view {stall}");
    assert!(
        off.replies == 0 && off.counted.values().all(|v| *v == 0),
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

/// Watches `lag` until `WINDOW` after its first stall at or above `from`, lifting the
/// certification refusal once it has left that view. Gives up `STALL_LIMIT` after the call if
/// it never stalls (the check then fails).
pub async fn settle(sim: &Sim, log: &mut Log, lag: usize, from: View) {
    let step = Duration::from_millis(100);
    let signer = signer(lag);
    let (mut waited, mut stalled_at) = (Duration::ZERO, None);
    loop {
        log.pull();
        let seen = exit(&log.events, signer, from);
        if seen.left.is_some() {
            sim.refuse.lift();
        }
        if seen.stall.is_some() && stalled_at.is_none() {
            stalled_at = Some(waited);
        }
        match stalled_at {
            Some(at) if waited >= at + WINDOW => break,
            None if waited >= STALL_LIMIT => break,
            _ => {}
        }
        sim.context.sleep(step).await;
        waited += step;
    }
    sim.refuse.lift();
}

/// How long a check watches the lagging node after its first stall: with L3 it recovers in a
/// few seconds; with L3 off it must make no transition out of that view in all that time.
pub const WINDOW: Duration = Duration::from_secs(30);

/// How long a check waits for the lagging node's first stall.
const STALL_LIMIT: Duration = Duration::from_secs(120);

#[cfg(test)]
#[path = "l3_tests.rs"]
mod tests;
