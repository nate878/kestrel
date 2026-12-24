//! Measurements taken from outside the engine (PR 5c, T10 and T11): bytes each node hands to
//! the network, by channel, counted at its senders; and when each finalized block was built
//! (its own timestamp) and when each node finalized and delivered it. Nothing here is inside Commonware.
//!
//! Bytes are the messages' encoded bytes times the recipients the network accepted them for,
//! which is what the simulated network carries; it adds no framing, so real links (the hybrid
//! handshake's encryption and TCP/IP headers) carry somewhat more.

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use bytes::Buf as _;
use commonware_actor::{Feedback, Unreliable};
use commonware_p2p::{CheckedSender, LimitedSender, Recipients};
use commonware_runtime::IoBufs;
use commonware_utils::sync::Mutex;

use crate::ledger::D;

/// Milliseconds of simulated time.
pub fn ms(now: SystemTime) -> u64 {
    let since = now.duration_since(UNIX_EPOCH).unwrap_or(Duration::ZERO);
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

/// One block as its leader built it: first seen as its leader's notarize vote leaves, then
/// filled in from the finalized block itself.
#[derive(Clone, Debug)]
pub struct Built {
    pub view: u64,
    /// The member that built it.
    pub by: usize,
    /// When it was built (ms): when its leader's notarize vote left (the leader votes as it
    /// proposes), or, for a block first seen delivered, its header's timestamp.
    pub at: u64,
    /// Its height; zero until it is delivered.
    pub height: u64,
    /// The transfers it carries.
    pub payments: u32,
    /// How many of them carry their sender's keys: accounts' first sends.
    pub first_sends: u32,
    /// When each of its load's transfers was submitted (ms), for the payment proxy.
    pub arrivals: Vec<u64>,
}

#[derive(Default)]
struct Inner {
    /// (node, channel) → bytes sent, since the window opened.
    bytes: BTreeMap<(usize, u64), u64>,
    /// Whether bytes are being counted.
    counting: bool,
    /// When the window opened and closed (ms).
    window: (u64, u64),
    built: BTreeMap<D, Built>,
    /// (node, block) → when the node reported the block's finalization (ms). First report.
    finalized: BTreeMap<(usize, D), u64>,
    /// (node, block) → when marshal delivered the finalized block to the node's application.
    delivered: BTreeMap<(usize, D), u64>,
}

#[derive(Clone, Default)]
pub struct Meter(Arc<Mutex<Inner>>);

impl Meter {
    /// Starts counting bytes from `now`.
    pub fn open(&self, now: SystemTime) {
        let mut inner = self.0.lock();
        inner.bytes.clear();
        inner.counting = true;
        inner.window = (ms(now), ms(now));
    }

    /// Stops counting bytes at `now`.
    pub fn close(&self, now: SystemTime) {
        let mut inner = self.0.lock();
        inner.counting = false;
        inner.window.1 = ms(now);
    }

    fn sent(&self, node: usize, channel: u64, bytes: u64) {
        let mut inner = self.0.lock();
        if inner.counting {
            *inner.bytes.entry((node, channel)).or_default() += bytes;
        }
    }

    /// Records `block` as built, at its first sighting: its leader's notarize vote, or its
    /// delivery.
    pub fn built(&self, block: D, built: Built) {
        self.0.lock().built.entry(block).or_insert(built);
    }

    /// What the delivered block itself says: its height and transfers. A block first seen at
    /// delivery is recorded whole.
    pub fn contents(&self, block: D, built: Built) {
        let mut inner = self.0.lock();
        let entry = inner.built.entry(block).or_insert_with(|| built.clone());
        if entry.height == 0 {
            entry.height = built.height;
            entry.payments = built.payments;
            entry.first_sends = built.first_sends;
            entry.arrivals = built.arrivals;
        }
    }

    pub fn finalized(&self, node: usize, block: D, now: SystemTime) {
        self.0
            .lock()
            .finalized
            .entry((node, block))
            .or_insert(ms(now));
    }

    pub fn delivered(&self, node: usize, block: D, now: SystemTime) {
        self.0
            .lock()
            .delivered
            .entry((node, block))
            .or_insert(ms(now));
    }

    /// Bytes per second each of `nodes` sent on `channel` over the window.
    pub fn rate(&self, node: usize, channel: u64) -> f64 {
        let inner = self.0.lock();
        let seconds = (inner.window.1.saturating_sub(inner.window.0)) as f64 / 1000.0;
        let bytes = inner.bytes.get(&(node, channel)).copied().unwrap_or(0);
        if seconds > 0.0 {
            bytes as f64 / seconds
        } else {
            0.0
        }
    }

    /// Wraps `node`'s sender on `channel` so every accepted message is counted.
    pub fn wrap<S>(&self, node: usize, channel: u64, inner: S) -> Metered<S> {
        Metered {
            inner,
            meter: self.clone(),
            node,
            channel,
        }
    }

    /// Every block built in `[from, to)` (ms) whose view is above zero, with its build record.
    pub fn built_between(&self, from: u64, to: u64) -> Vec<(D, Built)> {
        let inner = self.0.lock();
        inner
            .built
            .iter()
            .filter(|(_, b)| b.at >= from && b.at < to)
            .map(|(d, b)| (*d, b.clone()))
            .collect()
    }

    /// When `node` reported `block` finalized, if it did.
    pub fn finalized_at(&self, node: usize, block: &D) -> Option<u64> {
        self.0.lock().finalized.get(&(node, *block)).copied()
    }

    /// When marshal delivered `block` to `node`'s application, if it did.
    pub fn delivered_at(&self, node: usize, block: &D) -> Option<u64> {
        self.0.lock().delivered.get(&(node, *block)).copied()
    }
}

/// A sender whose accepted messages the meter counts.
#[derive(Clone)]
pub struct Metered<S> {
    inner: S,
    meter: Meter,
    node: usize,
    channel: u64,
}

pub struct MeteredChecked<'a, S: LimitedSender + 'a> {
    inner: S::Checked<'a>,
    meter: Meter,
    node: usize,
    channel: u64,
}

impl<S: LimitedSender> LimitedSender for Metered<S> {
    type PublicKey = S::PublicKey;
    type Checked<'a>
        = MeteredChecked<'a, S>
    where
        Self: 'a;

    fn check(
        &mut self,
        recipients: Recipients<Self::PublicKey>,
    ) -> Result<Self::Checked<'_>, SystemTime> {
        let inner = self.inner.check(recipients)?;
        Ok(MeteredChecked {
            inner,
            meter: self.meter.clone(),
            node: self.node,
            channel: self.channel,
        })
    }
}

impl<S: LimitedSender> CheckedSender for MeteredChecked<'_, S> {
    type PublicKey = S::PublicKey;

    fn recipients(&self) -> Vec<Self::PublicKey> {
        self.inner.recipients()
    }

    fn send(self, message: impl Into<IoBufs> + Send, priority: bool) -> Unreliable<Feedback> {
        let message = message.into();
        let copies = self.inner.recipients().len() as u64;
        let bytes = message.remaining() as u64;
        self.meter.sent(self.node, self.channel, bytes * copies);
        self.inner.send(message, priority)
    }
}

/// The nearest-rank `p`-th percentile (0 < p ≤ 100) of `values`, or `None` when empty.
pub fn percentile(values: &mut [u64], p: u32) -> Option<u64> {
    if values.is_empty() {
        return None;
    }
    values.sort_unstable();
    let rank = (u64::from(p) * values.len() as u64).div_ceil(100).max(1);
    let index = usize::try_from(rank - 1)
        .unwrap_or(usize::MAX)
        .min(values.len() - 1);
    Some(values[index])
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use commonware_p2p::{Recipients, Sender as _};
    use commonware_runtime::{Clock as _, Runner as _};

    use super::*;
    use crate::committee::Validators;
    use crate::harness::runner;
    use crate::network::{self, Home, VOTE};

    /// A message to all counts once per peer the network accepts it for, and only while the
    /// window is open; the rate is over the window.
    #[test]
    fn counts_bytes_times_recipients_in_the_window() {
        runner(7, Duration::from_secs(10)).start(|context| async move {
            let validators = Validators::equal(4);
            let oracle = network::start(&context, &validators.keys, &[]).await;
            Home::healthy(1).apply(&oracle, &validators.keys).await;
            let meter = Meter::default();
            let channels = network::register(&oracle, &validators.keys[0]).await;
            let mut sender = meter.wrap(0, VOTE, channels.vote.0);
            let sent = sender.send(Recipients::All, vec![0u8; 100], false);
            assert_eq!(sent.len(), 3);
            assert_eq!(meter.rate(0, VOTE), 0.0, "closed window counts nothing");
            meter.open(context.current());
            sender.send(Recipients::All, vec![0u8; 100], false);
            sender.send(
                Recipients::One(validators.keys[1].clone()),
                vec![0u8; 50],
                false,
            );
            context.sleep(Duration::from_secs(2)).await;
            meter.close(context.current());
            assert_eq!(meter.rate(0, VOTE), (3.0 * 100.0 + 50.0) / 2.0);
        });
    }

    #[test]
    fn nearest_rank() {
        let mut v: Vec<u64> = (1..=100).collect();
        assert_eq!(percentile(&mut v, 50), Some(50));
        assert_eq!(percentile(&mut v, 99), Some(99));
        assert_eq!(percentile(&mut v, 100), Some(100));
        assert_eq!(percentile(&mut [7], 50), Some(7));
        assert_eq!(percentile(&mut [], 50), None);
    }
}
