//! Block production's time (execution BP1): the leader waits until its clock reaches its
//! parent's time plus BV1's spacing, then uses its clock. The store and the ledger never read a
//! clock; this is the node's.

use commonware_runtime::Clock;
use kestrel_execution::ledger::validity::SPACING_MS;
use std::time::{Duration, UNIX_EPOCH};

/// The proposal's `timestamp_ms` on a parent at `parent_ms`: at least `parent_ms + 50`,
/// waiting on the runtime's timer until then. `None` when no time can follow the parent's.
pub async fn timestamp(clock: &impl Clock, parent_ms: u64) -> Option<u64> {
    let earliest = parent_ms.checked_add(SPACING_MS)?;
    let deadline = UNIX_EPOCH.checked_add(Duration::from_millis(earliest))?;
    clock.sleep_until(deadline).await;
    // A clock that stepped back during the wait still gives a valid time; AP4 pauses the node.
    Some(now_ms(clock).max(earliest))
}

fn now_ms(clock: &impl Clock) -> u64 {
    clock
        .current()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| {
            u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
        })
}
