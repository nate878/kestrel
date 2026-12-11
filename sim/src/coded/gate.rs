//! Test filters on what a coded node sends (T6's B2 runs). Each node has one `Gate` for the
//! whole run, across restarts. CW's shard engine disperses a leader's shards one recipient at
//! a time and relays a validated shard to all (`marshal/coding/shards/engine.rs`, `send` with
//! `Recipients::One` and `Recipients::All`), so dropping a node's sends to all on the shard
//! channel is the node dying right after it validated its shard and voted, before it relayed.
//! Blocking a node's backfill channel keeps it from serving whole blocks to marshal's resolver.

use std::sync::Arc;
use std::time::SystemTime;

use commonware_actor::{Feedback, Unreliable};
use commonware_p2p::{CheckedSender, LimitedSender, Recipients};
use commonware_runtime::IoBufs;
use commonware_utils::sync::Mutex;

use crate::network::{BACKFILL, SHARDS};

#[derive(Default)]
struct Rules {
    no_relays: bool,
    no_backfill: bool,
}

#[derive(Clone, Default)]
pub struct Gate(Arc<Mutex<Rules>>);

impl Gate {
    /// While `on`, the node's shard relays (sends to all on the shard channel) are dropped.
    pub fn drop_relays(&self, on: bool) {
        self.0.lock().no_relays = on;
    }

    /// While `on`, everything the node sends on the backfill channel is dropped.
    pub fn drop_backfill(&self, on: bool) {
        self.0.lock().no_backfill = on;
    }

    fn drops<P: commonware_cryptography::PublicKey>(
        &self,
        channel: u64,
        recipients: &Recipients<P>,
    ) -> bool {
        let rules = self.0.lock();
        (rules.no_backfill && channel == BACKFILL)
            || (rules.no_relays && channel == SHARDS && matches!(recipients, Recipients::All))
    }

    pub fn wrap<S>(&self, channel: u64, inner: S) -> Gated<S> {
        Gated {
            inner,
            gate: self.clone(),
            channel,
        }
    }
}

#[derive(Clone)]
pub struct Gated<S> {
    inner: S,
    gate: Gate,
    channel: u64,
}

/// A dropped send reaches no one, as if the node had died before making it.
pub struct GatedChecked<'a, S: LimitedSender + 'a>(Option<S::Checked<'a>>);

impl<S: LimitedSender> LimitedSender for Gated<S> {
    type PublicKey = S::PublicKey;
    type Checked<'a>
        = GatedChecked<'a, S>
    where
        Self: 'a;

    fn check(
        &mut self,
        recipients: Recipients<Self::PublicKey>,
    ) -> Result<Self::Checked<'_>, SystemTime> {
        if self.gate.drops(self.channel, &recipients) {
            return Ok(GatedChecked(None));
        }
        Ok(GatedChecked(Some(self.inner.check(recipients)?)))
    }
}

impl<S: LimitedSender> CheckedSender for GatedChecked<'_, S> {
    type PublicKey = S::PublicKey;

    fn recipients(&self) -> Vec<Self::PublicKey> {
        self.0.as_ref().map(|c| c.recipients()).unwrap_or_default()
    }

    fn send(self, message: impl Into<IoBufs> + Send, priority: bool) -> Unreliable<Feedback> {
        match self.0 {
            Some(checked) => checked.send(message, priority),
            None => Unreliable::rejected(),
        }
    }
}
