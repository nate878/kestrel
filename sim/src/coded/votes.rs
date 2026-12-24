//! When each vote left its sender and reached each peer, and when each view ended at each
//! member (T9; Codex review of PR 5c). Measured from outside the engine: a tap on every coded
//! node's vote sender and receiver, which decodes each vote for its view and kind, and the
//! node's reporter, whose first certificate for a view (notarization, nullification or
//! finalization) is the member leaving that view. Times are ms of simulated time.

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::SystemTime;

use commonware_actor::{Feedback, Unreliable};
use commonware_codec::DecodeExt as _;
use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::types::Vote;
use commonware_p2p::{CheckedSender, LimitedSender, Message, Recipients};
use commonware_runtime::{Clock as _, IoBuf, IoBufs, deterministic};
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::coded::Commit;
use crate::ledger::D;
use crate::meter::{Built, Meter, ms};
use crate::network::Receiver;

/// A vote's kind.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum Kind {
    Notarize,
    Nullify,
    Finalize,
}

#[derive(Default)]
struct Inner {
    /// (node, view, kind) → (times sent, first send).
    sent: BTreeMap<(usize, u64, Kind), (u64, u64)>,
    /// (receiver, sender, view, kind) → first receipt.
    received: BTreeMap<(usize, usize, u64, Kind), u64>,
    /// (node, view) → when the node first reported a certificate for the view.
    ended: BTreeMap<(usize, u64), u64>,
    /// Members whose finalize votes are dropped as they are sent (`drop_finalizes`,
    /// `withhold_finalizes`).
    withheld: BTreeSet<usize>,
    /// (node, peer) → own votes the vote sender's rate limit refused for the peer (decision
    /// 0047's burst).
    refused: BTreeMap<(usize, usize), u64>,
}

/// Shared across every node of one run.
#[derive(Clone)]
pub struct Votes {
    context: Arc<deterministic::Context>,
    keys: Arc<Vec<ValidatorKey>>,
    /// Each block's first notarize vote is its leader's, sent as it proposes (`Built`).
    meter: Meter,
    inner: Arc<Mutex<Inner>>,
}

fn decode(message: IoBuf) -> Option<(u64, Kind)> {
    decode_vote(message).map(|(view, kind, _)| (view, kind))
}

/// A vote's view and kind, and the block a notarize names.
fn decode_vote(message: IoBuf) -> Option<(u64, Kind, Option<D>)> {
    let vote = Vote::<Scheme, Commit>::decode(message).ok()?;
    let (kind, block) = match &vote {
        Vote::Notarize(n) => (Kind::Notarize, Some(n.proposal.payload.block())),
        Vote::Nullify(_) => (Kind::Nullify, None),
        Vote::Finalize(_) => (Kind::Finalize, None),
    };
    Some((vote.view().get(), kind, block))
}

impl Votes {
    pub fn new(context: deterministic::Context, keys: Vec<ValidatorKey>, meter: Meter) -> Self {
        Self {
            context: Arc::new(context),
            keys: Arc::new(keys),
            meter,
            inner: Arc::default(),
        }
    }

    /// While `on`, every finalize vote any node sends is dropped, as if lost (T17's filter,
    /// on the coded stack): views advance on certified notarizations, and nothing finalizes.
    pub fn drop_finalizes(&self, on: bool) {
        let all = if on { 0..self.keys.len() } else { 0..0 };
        self.withhold_finalizes(all);
    }

    /// From now on, only `members`' finalize votes are dropped as they are sent: faulty members
    /// that withhold them and vote otherwise.
    pub fn withhold_finalizes(&self, members: impl IntoIterator<Item = usize>) {
        self.inner.lock().withheld = members.into_iter().collect();
    }

    fn now(&self) -> u64 {
        ms(self.context.current())
    }

    /// Records that `node` reported a certificate for `view`.
    pub fn ended(&self, node: usize, view: u64) {
        let now = self.now();
        self.inner.lock().ended.entry((node, view)).or_insert(now);
    }

    /// When `node` left `view`, if it reported a certificate for it.
    pub fn ended_at(&self, node: usize, view: u64) -> Option<u64> {
        self.inner.lock().ended.get(&(node, view)).copied()
    }

    /// How many times `node` sent a vote of `kind` in `view`, and when it first did.
    pub fn sent(&self, node: usize, view: u64, kind: Kind) -> Option<(u64, u64)> {
        self.inner.lock().sent.get(&(node, view, kind)).copied()
    }

    /// Every vote `node` sent: (view, kind) → (times, first send).
    pub fn sent_by(&self, node: usize) -> Vec<((u64, Kind), (u64, u64))> {
        let inner = self.inner.lock();
        inner
            .sent
            .iter()
            .filter(|((n, _, _), _)| *n == node)
            .map(|(&(_, view, kind), &at)| ((view, kind), at))
            .collect()
    }

    /// When `receiver` first received `sender`'s vote of `kind` in `view`.
    pub fn received_at(
        &self,
        receiver: usize,
        sender: usize,
        view: u64,
        kind: Kind,
    ) -> Option<u64> {
        let inner = self.inner.lock();
        inner.received.get(&(receiver, sender, view, kind)).copied()
    }

    /// Own votes the vote sender's rate limit refused, by (node, peer).
    pub fn refused(&self) -> BTreeMap<(usize, usize), u64> {
        self.inner.lock().refused.clone()
    }

    /// Taps member `node`'s channel; only the vote channel (`vote`) is read, and any other
    /// passes through untouched.
    pub fn tap<S>(
        &self,
        node: usize,
        (sender, receiver): (S, Receiver),
        vote: bool,
    ) -> (Sent<S>, Received) {
        let sent = Sent {
            inner: sender,
            votes: self.clone(),
            node,
            vote,
        };
        let received = Received {
            inner: receiver,
            votes: self.clone(),
            node,
            vote,
        };
        (sent, received)
    }
}

#[derive(Clone)]
pub struct Sent<S> {
    inner: S,
    votes: Votes,
    node: usize,
    vote: bool,
}

pub struct SentChecked<'a, S: LimitedSender + 'a> {
    inner: S::Checked<'a>,
    votes: Votes,
    node: usize,
    vote: bool,
}

impl<S: LimitedSender<PublicKey = ValidatorKey>> LimitedSender for Sent<S> {
    type PublicKey = S::PublicKey;
    type Checked<'a>
        = SentChecked<'a, S>
    where
        Self: 'a;

    fn check(
        &mut self,
        recipients: Recipients<Self::PublicKey>,
    ) -> Result<Self::Checked<'_>, SystemTime> {
        if !self.vote {
            return Ok(SentChecked {
                inner: self.inner.check(recipients)?,
                votes: self.votes.clone(),
                node: self.node,
                vote: false,
            });
        }
        let asked: Vec<usize> = {
            let keys = &self.votes.keys;
            let index = |k: &ValidatorKey| keys.iter().position(|v| v == k);
            match &recipients {
                Recipients::All => (0..keys.len()).filter(|&j| j != self.node).collect(),
                Recipients::Some(list) => list.iter().filter_map(index).collect(),
                Recipients::One(k) => index(k).into_iter().collect(),
            }
        };
        let checked = self.inner.check(recipients);
        let allowed: Vec<usize> = match &checked {
            Ok(c) => {
                let keys = &self.votes.keys;
                c.recipients()
                    .iter()
                    .filter_map(|k| keys.iter().position(|v| v == k))
                    .collect()
            }
            Err(_) => Vec::new(),
        };
        {
            let mut inner = self.votes.inner.lock();
            for peer in asked.into_iter().filter(|p| !allowed.contains(p)) {
                *inner.refused.entry((self.node, peer)).or_default() += 1;
            }
        }
        Ok(SentChecked {
            inner: checked?,
            votes: self.votes.clone(),
            node: self.node,
            vote: true,
        })
    }
}

impl<S: LimitedSender> CheckedSender for SentChecked<'_, S> {
    type PublicKey = S::PublicKey;

    fn recipients(&self) -> Vec<Self::PublicKey> {
        self.inner.recipients()
    }

    fn send(self, message: impl Into<IoBufs> + Send, priority: bool) -> Unreliable<Feedback> {
        let message = message.into().coalesce();
        if !self.vote {
            return self.inner.send(message, priority);
        }
        if let Some((view, kind, block)) = decode_vote(message.clone()) {
            let now = self.votes.now();
            if let Some(block) = block {
                let built = Built {
                    view,
                    by: self.node,
                    at: now,
                    height: 0,
                    payments: 0,
                    first_sends: 0,
                    arrivals: Vec::new(),
                };
                self.votes.meter.built(block, built);
            }
            let mut inner = self.votes.inner.lock();
            let entry = inner
                .sent
                .entry((self.node, view, kind))
                .or_insert((0, now));
            entry.0 += 1;
            if kind == Kind::Finalize && inner.withheld.contains(&self.node) {
                return Unreliable::rejected();
            }
        }
        self.inner.send(message, priority)
    }
}

pub struct Received {
    inner: Receiver,
    votes: Votes,
    node: usize,
    vote: bool,
}

impl std::fmt::Debug for Received {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Received")
    }
}

impl commonware_p2p::Receiver for Received {
    type Error = <Receiver as commonware_p2p::Receiver>::Error;
    type PublicKey = ValidatorKey;

    async fn recv(&mut self) -> Result<Message<ValidatorKey>, Self::Error> {
        let (from, message) = self.inner.recv().await?;
        if !self.vote {
            return Ok((from, message));
        }
        let sender = self.votes.keys.iter().position(|k| *k == from);
        if let (Some(sender), Some((view, kind))) = (sender, decode(message.clone())) {
            let now = self.votes.now();
            let mut inner = self.votes.inner.lock();
            inner
                .received
                .entry((self.node, sender, view, kind))
                .or_insert(now);
        }
        Ok((from, message))
    }

    fn capacity(&self) -> std::num::NonZeroUsize {
        self.inner.capacity()
    }
}
