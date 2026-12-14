//! The store writer's slot for certifications and builds (execution AP7; decision 0042).
//! `StoreTask::certify` and `build` carry their view and take this slot before the store's
//! write lock. It is handed to the newest waiting view first, and the store task holds it until
//! its work ends, so a current-view request waits behind at most the one store call already
//! running, never behind a backlog of stale views, whatever callers are cancelled.
//!
//! CW keeps a deferred verification alive after Simplex drops it, until a finalization, a claim
//! of its round or the epoch's retirement drops its gate (`marshal/coding/marshaled.rs:1004-1013`,
//! `marshal/application/gates.rs:159-203`; F6's O5), so during a finality stall such a backlog
//! grows by about one a view. A request at or below the finalized view never runs: CW has
//! pruned its gate and Simplex no longer certifies the view. Older views above it still run when
//! nothing newer waits, because Simplex certifies notarized views below its current one
//! (`simplex/actors/voter/actor.rs:1285-1303`).
//!
//! One slot, because the store serves one request at a time (AP3): a second slot would only
//! queue a second request in the write lock's arrival order, where the current view could wait
//! behind it. Deliveries and pruning take the lock without the slot, in arrival order; marshal
//! bounds deliveries (`max_pending_acks`).

use commonware_utils::sync::Mutex;
use core::cmp::Reverse;
use futures::channel::oneshot;
use std::collections::BTreeMap;
use std::sync::Arc;

struct State {
    /// Slots in use, and how many there are: one, or more in the measurement only.
    busy: usize,
    slots: usize,
    /// The highest finalized view (marshal's `Update::Tip`).
    finalized: u64,
    /// Waiters by view, then arrival reversed: the last is served first, so the newest view
    /// goes first and equal views in arrival order.
    waiting: BTreeMap<(u64, Reverse<u64>), oneshot::Sender<Permit>>,
    arrivals: u64,
}

/// The gate, shared by every clone of the application.
#[derive(Clone)]
pub struct Gate(Arc<Mutex<State>>);

impl Default for Gate {
    fn default() -> Self {
        Self::with_slots(1)
    }
}

/// A waiter's entry, removed when the waiter is dropped: the map holds live waiters only. A
/// permit already sent to it is dropped with its receiver and moves on.
struct Waiting<'a> {
    gate: &'a Gate,
    key: (u64, Reverse<u64>),
    rx: oneshot::Receiver<Permit>,
}

impl Drop for Waiting<'_> {
    fn drop(&mut self) {
        self.gate.0.lock().waiting.remove(&self.key);
    }
}

/// The slot: the holder may call the store. Dropping it hands the slot on.
pub struct Permit(Option<Gate>);

impl Drop for Permit {
    fn drop(&mut self) {
        if let Some(gate) = self.0.take() {
            gate.release();
        }
    }
}

impl Gate {
    /// One slot in the node; more only to measure the choice (decision 0042).
    pub(crate) fn with_slots(slots: usize) -> Self {
        Self(Arc::new(Mutex::new(State {
            busy: 0,
            slots,
            finalized: 0,
            waiting: BTreeMap::new(),
            arrivals: 0,
        })))
    }

    /// The slot for a request of `view`; `None` once `view` is at or below the finalized view,
    /// on arrival or while waiting. Cancel-safe: a dropped waiter removes its entry, and a
    /// permit handed to it moves on.
    pub async fn acquire(&self, view: u64) -> Option<Permit> {
        let mut waiter = {
            let mut state = self.0.lock();
            if view <= state.finalized {
                return None;
            }
            if state.busy < state.slots {
                state.busy += 1;
                return Some(Permit(Some(self.clone())));
            }
            let (tx, rx) = oneshot::channel();
            state.arrivals += 1;
            let key = (view, Reverse(state.arrivals));
            state.waiting.insert(key, tx);
            Waiting {
                gate: self,
                key,
                rx,
            }
        };
        (&mut waiter.rx).await.ok()
    }

    /// Whether `view` is at or below the finalized view: rechecked when a request starts.
    pub fn is_finalized(&self, view: u64) -> bool {
        view <= self.0.lock().finalized
    }

    /// Requests waiting for the slot, for tests.
    #[cfg(test)]
    pub(crate) fn waiting(&self) -> usize {
        self.0.lock().waiting.len()
    }

    /// Marshal finalized `view`: every waiter at or below it is released without the slot.
    pub fn finalized(&self, view: u64) {
        let mut state = self.0.lock();
        state.finalized = state.finalized.max(view);
        let live = state
            .waiting
            .split_off(&(view.saturating_add(1), Reverse(u64::MAX)));
        // Dropping the stale senders releases their waiters with `None`.
        state.waiting = live;
    }

    /// Hands the slot to the newest live waiter, or frees it.
    fn release(&self) {
        loop {
            let next = {
                let mut state = self.0.lock();
                match state.waiting.pop_last() {
                    Some(((view, _), tx)) if view > state.finalized => tx,
                    Some(_) => continue,
                    None => {
                        state.busy -= 1;
                        return;
                    }
                }
            };
            match next.send(Permit(Some(self.clone()))) {
                Ok(()) => return,
                // The waiter was cancelled: disarm the permit and try the next one.
                Err(mut permit) => permit.0 = None,
            }
        }
    }
}

#[cfg(test)]
#[path = "gate_tests.rs"]
mod tests;
