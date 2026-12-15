//! Sync progress (decision 0053, D-1 and D-9): what a syncing start has accepted, for operators
//! (metrics) and for its no-progress deadline (one signal). Only real progress counts: newly
//! accepted state operations, a newly written block batch, and the offer or pins accepted the
//! first time. A repeated valid reply is not progress, so no peer can keep a sync alive.

use commonware_runtime::Metrics;
use commonware_runtime::telemetry::metrics::{Counter, Gauge, raw};
use commonware_utils::channel::watch;
use core::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

/// The metrics, and the signal the deadline restarts on. The peer count is CW p2p's
/// `connected` metric.
#[derive(Clone)]
pub struct Progress {
    operations: Counter,
    bytes: Counter,
    blocks: Counter,
    last_valid_ms: Gauge,
    signal: Arc<watch::Sender<u64>>,
    offered: Arc<AtomicBool>,
    pinned: Arc<AtomicBool>,
}

impl Progress {
    /// Registers the metrics under `context`'s label.
    pub fn new(context: &impl Metrics) -> Self {
        let (signal, _) = watch::channel(0);
        Self {
            operations: context.register(
                "operations",
                "state operations in accepted sync replies",
                raw::Counter::default(),
            ),
            bytes: context.register(
                "bytes",
                "bytes of sync replies that made progress",
                raw::Counter::default(),
            ),
            blocks: context.register(
                "blocks",
                "retained blocks written by the backfill",
                raw::Counter::default(),
            ),
            last_valid_ms: context.register(
                "last_valid_reply_ms",
                "when the last sync reply that made progress arrived, in ms since the Unix epoch",
                raw::Gauge::default(),
            ),
            signal: Arc::new(signal),
            offered: Arc::default(),
            pinned: Arc::default(),
        }
    }

    /// The signal the deadline restarts on (`begin::stalled`).
    pub fn subscribe(&self) -> watch::Receiver<u64> {
        self.signal.subscribe()
    }

    /// Newly accepted state operations.
    pub fn state(&self, now: SystemTime, operations: u64, bytes: u64) {
        self.operations.inc_by(operations);
        self.advance(now, bytes);
    }

    /// A newly written block batch.
    pub fn blocks(&self, now: SystemTime, blocks: u64, bytes: u64) {
        self.blocks.inc_by(blocks);
        self.advance(now, bytes);
    }

    /// An offer accepted: progress the first time only.
    pub fn offer(&self, now: SystemTime) {
        if !self.offered.swap(true, Ordering::Relaxed) {
            self.advance(now, 0);
        }
    }

    /// Pins accepted: progress the first time only.
    pub fn pins(&self, now: SystemTime) {
        if !self.pinned.swap(true, Ordering::Relaxed) {
            self.advance(now, 0);
        }
    }

    fn advance(&self, now: SystemTime, bytes: u64) {
        self.bytes.inc_by(bytes);
        // The gauge is for operators; the deadline never reads the clock.
        let ms = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        self.last_valid_ms.set(ms);
        self.signal.send_modify(|n| *n = n.wrapping_add(1));
    }

    /// The operations, bytes and last progress time so far.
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
