//! Kestrel Patch 5: test-only hooks for the simulation (consensus spec H1–H5): a switch that
//! turns L3 off, an ordered trace of what L3 did and of every view transition a voter made
//! (with the stalled-ask reply that caused it, if one did), a count of each resolver's open
//! stalled-ask subscribers, and crash points. They are compiled only into Commonware's own
//! tests and into debug builds with Commonware's `mocks` feature, which Kestrel's simulation
//! enables as a dev-dependency.
//!
//! Every hook is inert outside [capture]: it records nothing, switches nothing and halts
//! nothing. Inside it, every log has a fixed maximum size ([MAX_EVENTS], [MAX_ENTRIES]); what
//! does not fit is counted in [Trace::dropped] instead of stored.
//!
//! All state is per thread: the deterministic runtime runs every task of a run on the thread
//! that starts it, so tests in parallel threads do not see each other's.

use commonware_cryptography::certificate::Membership;
use std::{
    cell::RefCell,
    collections::{BTreeMap, BTreeSet},
};

/// The most events a capture keeps.
pub const MAX_EVENTS: usize = 65_536;

/// The most entries a capture keeps in its bookkeeping (reply causes, notarizations awaiting
/// certification, open stalled asks), across all signers.
pub const MAX_ENTRIES: usize = 4_096;

/// One step, in the order the run made it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Event {
    /// A voter started: a new incarnation of the signer. Logged before it replays its journal.
    Started { signer: u32 },
    /// A voter reported `view` stalled to its resolver (Patch 3's `Stalled` message), whether
    /// or not L3 then acted on it.
    Stalled { signer: u32, view: u64 },
    /// The resolver counted a certificate as the first delivered for its open stalled ask at
    /// `stalled` (`kestrel_l3_recovered_total{kind}`), and handed it to the voter as `reply`.
    Counted {
        signer: u32,
        reply: u64,
        stalled: u64,
        kind: &'static str,
    },
    /// The voter entered view `to` from view `from`. `reply` is the counted reply whose
    /// certificate it was applying when it did: directly (a nullification or finalization), or
    /// through certifying the notarization that reply delivered. None for any other cause,
    /// journal replay included.
    Moved {
        signer: u32,
        from: u64,
        to: u64,
        reply: Option<u64>,
    },
}

/// What a capture recorded since it started or was last taken.
#[derive(Debug, Default)]
pub struct Trace {
    pub events: Vec<Event>,
    /// Events and entries that did not fit. A check must treat a nonzero count as a failure.
    pub dropped: u64,
}

#[derive(Default)]
struct Hooks {
    capturing: bool,
    l3_off: bool,
    trace: Trace,
    next_reply: u64,
    /// The reply id most recently counted, until the resolver hands it to its voter.
    outgoing: Option<u64>,
    /// Per signer, the reply its voter is applying now.
    causes: BTreeMap<u32, u64>,
    /// Per signer and view, the reply that delivered a notarization still being certified.
    notarized: BTreeMap<(u32, u64), u64>,
    /// Per signer, the views of its resolver's open stalled-ask subscribers.
    open: BTreeMap<u32, BTreeSet<u64>>,
    /// Per signer, the armed crash point.
    armed: BTreeMap<u32, &'static str>,
    /// The crash point a signer halted at, until taken.
    halted: Option<(u32, &'static str)>,
}

impl Hooks {
    fn entries(&self) -> usize {
        self.causes.len()
            + self.notarized.len()
            + self.open.values().map(BTreeSet::len).sum::<usize>()
    }

    fn log(&mut self, event: Event) {
        if self.trace.events.len() < MAX_EVENTS {
            self.trace.events.push(event);
        } else {
            self.trace.dropped += 1;
        }
    }

    /// Whether one more bookkeeping entry fits; counts it as dropped if not.
    fn room(&mut self) -> bool {
        let room = self.entries() < MAX_ENTRIES;
        if !room {
            self.trace.dropped += 1;
        }
        room
    }
}

thread_local! {
    static HOOKS: RefCell<Hooks> = RefCell::new(Hooks::default());
}

/// Runs `f` with every hook capturing, and with L3 on or off: off, each resolver ignores its
/// voter's stalled-view reports, so no stalled-view ask is made. Starts from empty logs; the
/// hooks are inert again, and their logs empty, when `f` returns or unwinds.
pub fn capture<R>(l3: bool, f: impl FnOnce() -> R) -> R {
    struct Reset;
    impl Drop for Reset {
        fn drop(&mut self) {
            HOOKS.with(|hooks| *hooks.borrow_mut() = Hooks::default());
        }
    }
    HOOKS.with(|hooks| {
        *hooks.borrow_mut() = Hooks {
            capturing: true,
            l3_off: !l3,
            ..Hooks::default()
        }
    });
    let _reset = Reset;
    f()
}

/// Runs `f` on the hooks while a capture is on.
fn with<R>(f: impl FnOnce(&mut Hooks) -> R) -> Option<R> {
    HOOKS.with(|hooks| {
        let mut hooks = hooks.borrow_mut();
        hooks.capturing.then(|| f(&mut hooks))
    })
}

/// The signer index of a membership, if it signs.
pub(crate) fn signer(me: Option<Membership>) -> Option<u32> {
    me.and_then(|m| m.signer()).map(|p| p.get())
}

/// Every event recorded since the capture started or this was last called.
pub fn take_trace() -> Trace {
    with(|hooks| std::mem::take(&mut hooks.trace)).unwrap_or_default()
}

/// The number of stalled-ask subscribers `signer`'s resolver holds open now: opened when the
/// resolver fetches the stalled view, closed when its delivery is ruled complete or dropped,
/// or when a retirement removes it (as Commonware's resolver removes subscribers).
pub fn open_stalled_asks(signer: u32) -> usize {
    with(|hooks| hooks.open.get(&signer).map_or(0, BTreeSet::len)).unwrap_or(0)
}

/// Arms a crash point: the next time `signer` reaches `point`, it halts there for good, and
/// [take_halted] reports it, so a test can kill it exactly there.
pub fn arm(signer: u32, point: &'static str) {
    with(|hooks| hooks.armed.insert(signer, point));
}

/// The signer and crash point that halted since the last call, if any.
pub fn take_halted() -> Option<(u32, &'static str)> {
    with(|hooks| hooks.halted.take()).flatten()
}

/// Whether `signer` must halt at `point`: true once per arming. The caller then never
/// proceeds past the point.
pub fn halt(signer: Option<u32>, point: &'static str) -> bool {
    let Some(signer) = signer else {
        return false;
    };
    with(|hooks| {
        if hooks.armed.get(&signer) != Some(&point) {
            return false;
        }
        hooks.armed.remove(&signer);
        hooks.halted = Some((signer, point));
        true
    })
    .unwrap_or(false)
}

/// A voter started (before replay): logs it and forgets the previous incarnation's state.
pub(crate) fn started(signer: Option<u32>) {
    let Some(signer) = signer else { return };
    with(|hooks| {
        hooks.causes.remove(&signer);
        hooks.notarized.retain(|(s, _), _| *s != signer);
        hooks.open.remove(&signer);
        hooks.log(Event::Started { signer });
    });
}

/// Logs a stalled-view report as the resolver receives it, and says whether L3 is off, in
/// which case the resolver ignores the report.
pub(crate) fn stalled(signer: Option<u32>, view: u64) -> bool {
    let Some(signer) = signer else { return false };
    with(|hooks| {
        hooks.log(Event::Stalled { signer, view });
        hooks.l3_off
    })
    .unwrap_or(false)
}

/// Logs a certificate counted for a stalled ask, and tags the voter message the resolver
/// sends next (it does so at once, without yielding) with the new reply id.
pub(crate) fn counted(signer: Option<u32>, stalled: u64, kind: &'static str) {
    let Some(signer) = signer else { return };
    with(|hooks| {
        let reply = hooks.next_reply;
        hooks.next_reply += 1;
        hooks.outgoing = Some(reply);
        hooks.log(Event::Counted {
            signer,
            reply,
            stalled,
            kind,
        });
    });
}

/// The reply id to tag a certificate message to the voter with, if the resolver just counted
/// it.
pub(crate) fn outgoing() -> Option<u64> {
    with(|hooks| hooks.outgoing.take()).flatten()
}

/// Marks `signer`'s voter as applying `reply` until the guard drops.
pub(crate) struct Cause(Option<u32>);

impl Cause {
    pub(crate) fn new(signer: Option<u32>, reply: Option<u64>) -> Self {
        let (Some(signer), Some(reply)) = (signer, reply) else {
            return Self(None);
        };
        let set = with(|hooks| {
            let room = hooks.room();
            if room {
                hooks.causes.insert(signer, reply);
            }
            room
        })
        .unwrap_or(false);
        Self(set.then_some(signer))
    }
}

impl Drop for Cause {
    fn drop(&mut self) {
        if let Some(signer) = self.0 {
            with(|hooks| hooks.causes.remove(&signer));
        }
    }
}

/// `signer`'s voter added a notarization of `view` that `reply` delivered: certifying it
/// later is caused by that reply.
pub(crate) fn notarized(signer: Option<u32>, view: u64, reply: Option<u64>) {
    let (Some(signer), Some(reply)) = (signer, reply) else {
        return;
    };
    with(|hooks| {
        if hooks.room() {
            hooks.notarized.insert((signer, view), reply);
        }
    });
}

/// The reply that delivered the notarization of `view` `signer`'s voter is now certifying,
/// if one did.
pub(crate) fn certifying(signer: Option<u32>, view: u64) -> Option<u64> {
    let signer = signer?;
    with(|hooks| {
        hooks
            .notarized
            .retain(|(s, v), _| *s != signer || *v >= view);
        hooks.notarized.remove(&(signer, view))
    })
    .flatten()
}

/// Logs a view transition of `signer`'s voter, with the reply it is applying, if any.
pub(crate) fn moved(signer: Option<u32>, from: u64, to: u64) {
    let Some(signer) = signer else { return };
    with(|hooks| {
        let reply = hooks.causes.get(&signer).copied();
        hooks.log(Event::Moved {
            signer,
            from,
            to,
            reply,
        });
    });
}

/// `signer`'s resolver opened a stalled-ask subscriber for `view`.
pub(crate) fn opened(signer: Option<u32>, view: u64) {
    let Some(signer) = signer else { return };
    with(|hooks| {
        if hooks.room() {
            hooks.open.entry(signer).or_default().insert(view);
        }
    });
}

/// `signer`'s resolver's stalled-ask subscriber for `view` is gone.
pub(crate) fn closed(signer: Option<u32>, view: u64) {
    let Some(signer) = signer else { return };
    with(|hooks| {
        if let Some(open) = hooks.open.get_mut(&signer) {
            open.remove(&view);
        }
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inert_outside_capture() {
        assert!(!stalled(Some(1), 5));
        counted(Some(1), 5, "finalization");
        opened(Some(1), 5);
        arm(1, "p");
        assert!(!halt(Some(1), "p"));
        assert!(take_trace().events.is_empty());
        assert_eq!(open_stalled_asks(1), 0);
    }

    #[test]
    fn capped() {
        capture(true, || {
            for view in 0..(MAX_EVENTS as u64 + 10) {
                stalled(Some(1), view);
            }
            for view in 0..(MAX_ENTRIES as u64 + 10) {
                opened(Some(2), view);
            }
            let trace = take_trace();
            assert_eq!(trace.events.len(), MAX_EVENTS);
            assert_eq!(trace.dropped, 20);
            assert_eq!(open_stalled_asks(2), MAX_ENTRIES);
        });
        assert!(take_trace().events.is_empty());
    }
}
