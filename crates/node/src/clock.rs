//! AP4: the clock watcher. It sleeps 1 s at a time on the runtime's timer and reads
//! `Clock::current` after each sleep. A clock that moved backward, or forward more than 1 s
//! beyond the sleep (a late wake included), pauses the node for 60 s of the timer: `verify`
//! stays pending and `propose` returns nothing (decision 0033). Votes on blocks already verified
//! continue; they are Simplex's and never ask the application.

use commonware_runtime::{Clock, Spawner};
use core::time::Duration;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::SystemTime;

/// The watcher's sleep.
pub const TICK: Duration = Duration::from_secs(1);
/// How far past the sleep a wake may land before it counts as a jump.
pub const SLACK: Duration = Duration::from_secs(1);
/// How long a jump pauses the node, on the runtime's timer.
pub const PAUSE: Duration = Duration::from_secs(60);

/// Whether the clock moved wrongly over one sleep of `slept` from `before` to `after`.
pub fn jumped(before: SystemTime, after: SystemTime, slept: Duration) -> bool {
    match after.duration_since(before) {
        Ok(moved) => moved > slept + SLACK,
        Err(_) => true,
    }
}

/// The pause, shared by the application.
#[derive(Clone, Default)]
pub struct Pause(Arc<AtomicBool>);

impl Pause {
    pub fn paused(&self) -> bool {
        self.0.load(Ordering::Acquire)
    }

    /// Starts the watcher under `context`, the node's own. It runs until the node stops.
    pub fn watch<C: Clock + Spawner>(context: C) -> Self {
        let pause = Self::default();
        let flag = pause.clone();
        context.spawn(move |context| async move {
            loop {
                let before = context.current();
                context.sleep(TICK).await;
                if jumped(before, context.current(), TICK) {
                    flag.0.store(true, Ordering::Release);
                    context.sleep(PAUSE).await;
                    flag.0.store(false, Ordering::Release);
                }
            }
        });
        pause
    }

    /// A pause set by hand, for tests.
    #[cfg(test)]
    pub(crate) fn set(&self, paused: bool) {
        self.0.store(paused, Ordering::Release);
    }
}
