//! Decision 0034's rebuild-depth alarm. A rebuild executes again the blocks between the
//! committed one and a certified block whose parent state is not held (execution AP5). The
//! cache keeps the path to the newest certified block (decision 0037), so that happens only
//! after a restart or when the node certifies a block on another branch. Every rebuilt block is
//! notarized, so the depth is large only while notarization runs far ahead of finalization or
//! of this node's commits; nothing caps it (open finding F6), and these metrics show how deep
//! it gets.

use commonware_runtime::{
    Metrics,
    telemetry::metrics::{Counter, Gauge, GaugeExt as _, MetricsExt as _},
};

use super::MAX_EXECUTED;

pub(super) struct Rebuilds {
    /// The most blocks one rebuild has executed again since the store opened.
    deepest: Gauge,
    /// Rebuilds of more blocks than the executed-state cache holds.
    deep: Counter,
}

impl Rebuilds {
    pub(super) fn register(context: &impl Metrics) -> Self {
        Self {
            deepest: context.gauge(
                "rebuild_depth_max",
                "most blocks one certification executed again from its ancestry",
            ),
            deep: context.counter(
                "deep_rebuilds",
                "certifications that executed again more blocks than the executed-state cache holds",
            ),
        }
    }

    /// Records a rebuild that executed `depth` ancestors again for the block at `height`; an
    /// error-level log and a count past the cache.
    pub(super) fn record(&self, depth: usize, height: u64) {
        if depth == 0 {
            return;
        }
        // A depth past `i64::MAX` cannot be held in memory; the gauge saturates.
        let _ = self
            .deepest
            .try_set_max(i64::try_from(depth).unwrap_or(i64::MAX));
        if depth > MAX_EXECUTED {
            self.deep.inc();
            tracing::error!(
                depth,
                height,
                cache = MAX_EXECUTED,
                "certification executed again more blocks than the executed-state cache holds, \
                 after a restart or a branch switch: finalization, or this node's commits, lag far \
                 behind notarization (decisions 0034, 0037)"
            );
        }
    }
}
