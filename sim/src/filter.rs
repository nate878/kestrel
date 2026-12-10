//! Test filters on what a node receives (consensus spec "L3 recovery checks", T4, T17). Each
//! node has one `Inbound` for the whole run, across restarts; a scenario sets and lifts its
//! rules while the run goes on. A dropped message is discarded on arrival, never queued.

use std::sync::Arc;

use commonware_codec::DecodeExt as _;
use commonware_consensus::simplex::types::Vote;
use commonware_p2p::Message;
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::ledger::D;
use crate::network::Receiver;

/// Which votes to drop: called with the sender's member index and the decoded vote.
pub type VoteRule = Box<dyn Fn(usize, &Vote<Scheme, D>) -> bool + Send>;

#[derive(Default)]
struct Rules {
    certificates: bool,
    votes: Option<VoteRule>,
}

/// The rules for one node's incoming votes and certificates.
#[derive(Clone, Default)]
pub struct Inbound(Arc<Mutex<Rules>>);

impl Inbound {
    /// Drops every certificate-channel message to the node while `on`.
    pub fn drop_certificates(&self, on: bool) {
        self.0.lock().certificates = on;
    }

    /// Drops every incoming vote for which `rule` holds, until `pass_votes`.
    pub fn drop_votes(&self, rule: impl Fn(usize, &Vote<Scheme, D>) -> bool + Send + 'static) {
        self.0.lock().votes = Some(Box::new(rule));
    }

    /// Lifts the vote rule.
    pub fn pass_votes(&self) {
        self.0.lock().votes = None;
    }

    /// Wraps one of the node's receivers: its vote channel's when `votes`, else its certificate
    /// channel's.
    pub fn wrap(&self, inner: Receiver, keys: &[ValidatorKey], votes: bool) -> Filtered {
        Filtered {
            inner,
            rules: self.clone(),
            keys: keys.to_vec(),
            votes,
        }
    }

    fn drops(
        &self,
        keys: &[ValidatorKey],
        votes: bool,
        (from, message): &Message<ValidatorKey>,
    ) -> bool {
        let rules = self.0.lock();
        if !votes {
            return rules.certificates;
        }
        let Some(rule) = rules.votes.as_ref() else {
            return false;
        };
        let Some(sender) = keys.iter().position(|k| k == from) else {
            return false;
        };
        // A vote that does not decode reaches the engine, which judges it as usual.
        Vote::<Scheme, D>::decode(message.clone()).is_ok_and(|vote| rule(sender, &vote))
    }
}

/// A receiver that discards what its node's `Inbound` rules drop.
#[derive(Debug)]
pub struct Filtered {
    inner: Receiver,
    rules: Inbound,
    keys: Vec<ValidatorKey>,
    votes: bool,
}

impl std::fmt::Debug for Inbound {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Inbound")
    }
}

impl commonware_p2p::Receiver for Filtered {
    type Error = <Receiver as commonware_p2p::Receiver>::Error;
    type PublicKey = ValidatorKey;

    async fn recv(&mut self) -> Result<Message<ValidatorKey>, Self::Error> {
        loop {
            let message = self.inner.recv().await?;
            if !self.rules.drops(&self.keys, self.votes, &message) {
                return Ok(message);
            }
        }
    }

    fn capacity(&self) -> std::num::NonZeroUsize {
        self.inner.capacity()
    }
}
