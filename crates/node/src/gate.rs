//! The store's verification gate (decision 0042; F6). Verifications reach the store one at a
//! time through a single slot, handed to the newest waiting view first, so a current-view
//! verification waits behind at most the one store call already running, never behind a
//! backlog of stale views. CW keeps a verification alive after Simplex drops it, until a
//! finalization prunes its gate (`marshal/coding/marshaled.rs:1004-1013`,
//! `marshal/application/gates.rs:194-203`; F6's O5), so during a finality stall such a backlog
//! grows by about one a view.
//!
//! A verification at or below the finalized view never runs: CW prunes its gate at that
//! finalization and Simplex no longer certifies the view. Older views above it still run, when
//! nothing newer waits, because Simplex certifies notarized views below its current one
//! (`simplex/actors/voter/actor.rs:1285-1303`).
//!
//! One slot, because the store serves one request at a time (execution AP3): a second slot would
//! only queue a second verification in the store lock's arrival order, where the current view
//! could wait behind it.

use commonware_utils::sync::Mutex;
use futures::channel::oneshot;
use std::collections::BTreeMap;
use std::sync::Arc;

struct State {
    /// Slots in use, and how many there are: one, or more in the measurement only.
    busy: usize,
    slots: usize,
    /// The highest finalized view (marshal's `Update::Tip`).
    finalized: u64,
    /// Waiters by (view, arrival); the last is served first.
    waiting: BTreeMap<(u64, u64), oneshot::Sender<Permit>>,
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

    /// The slot for a verification of `view`; `None` once `view` is at or below the finalized
    /// view, whether on arrival or while waiting. Cancel-safe: a permit handed to a dropped
    /// waiter moves on.
    pub async fn acquire(&self, view: u64) -> Option<Permit> {
        let waiter = {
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
            let arrival = state.arrivals;
            state.waiting.insert((view, arrival), tx);
            rx
        };
        waiter.await.ok()
    }

    /// Marshal finalized `view`: every waiter at or below it is released without the slot.
    pub fn finalized(&self, view: u64) {
        let mut state = self.0.lock();
        state.finalized = state.finalized.max(view);
        let live = state.waiting.split_off(&(view.saturating_add(1), 0));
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
