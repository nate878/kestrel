//! Sync progress (decision 0053, D-1): what a syncing start has accepted, for operators. It
//! drives nothing: the syncing start's one bound is its total limit (D-10).

use commonware_runtime::Metrics;
use commonware_runtime::telemetry::metrics::{Counter, Gauge, raw};
use std::time::{SystemTime, UNIX_EPOCH};

/// The metrics. The peer count is CW p2p's `connected` metric.
#[derive(Clone)]
pub struct Progress {
    operations: Counter,
    bytes: Counter,
    blocks: Counter,
    last_valid_ms: Gauge,
}

impl Progress {
    /// Registers the metrics under `context`'s label.
    pub fn new(context: &impl Metrics) -> Self {
        Self {
            operations: context.register(
                "operations",
                "state operations in accepted sync replies",
                raw::Counter::default(),
            ),
            bytes: context.register(
                "bytes",
                "bytes of accepted sync replies: offers, state, blocks and pins",
                raw::Counter::default(),
            ),
            blocks: context.register(
                "blocks",
                "retained blocks written by the backfill",
                raw::Counter::default(),
            ),
            last_valid_ms: context.register(
                "last_valid_reply_ms",
                "when the last accepted sync reply arrived, in ms since the Unix epoch",
                raw::Gauge::default(),
            ),
        }
    }

    /// An accepted offer of `bytes`.
    pub fn offer(&self, now: SystemTime, bytes: u64) {
        self.accepted(now, bytes);
    }

    /// Accepted state operations.
    pub fn state(&self, now: SystemTime, operations: u64, bytes: u64) {
        self.operations.inc_by(operations);
        self.accepted(now, bytes);
    }

    /// A written block batch.
    pub fn blocks(&self, now: SystemTime, blocks: u64, bytes: u64) {
        self.blocks.inc_by(blocks);
        self.accepted(now, bytes);
    }

    /// Accepted pins of `bytes`.
    pub fn pins(&self, now: SystemTime, bytes: u64) {
        self.accepted(now, bytes);
    }

    fn accepted(&self, now: SystemTime, bytes: u64) {
        self.bytes.inc_by(bytes);
        let ms = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        self.last_valid_ms.set(ms);
    }

    /// The operations, bytes and last accepted reply time so far.
    pub fn read(&self) -> (u64, u64, i64) {
        (
            self.operations.get(),
            self.bytes.get(),
            self.last_valid_ms.get(),
        )
    }

    /// The blocks written so far.
    pub fn blocks_written(&self) -> u64 {
        self.blocks.get()
    }
}
