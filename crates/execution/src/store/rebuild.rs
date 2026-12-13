//! Decision 0034's rebuild-depth alarm. A rebuild executes again the blocks between the
//! committed one and a certified block whose parent state is not held (execution AP5). Every
//! one of them is notarized, so the depth grows only while the committee notarizes without
//! finalizing; nothing caps it, and these metrics show how deep it gets.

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

    /// Records a rebuild of `depth` blocks for the block at `height`; an error-level log and a
    /// count past the cache.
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
                "certification executed again more blocks than the executed-state cache holds: \
                 the committee is notarizing without finalizing (decision 0034)"
            );
        }
    }
}
