//! What every node released, judged as it is released (consensus spec "Checked in every
//! scenario"): votes that conflict under the signer spec's D4 table, and finalize votes
//! released before their block was synced (B3). Also every finalization each node reported and
//! every block's parent, for the M3 chain check (`finality.rs`), and the raw evidence reports.
//!
//! A node's own votes are observed at three places, so no path out of the voter is missed:
//! - its vote channel, as each vote is sent (`watch`);
//! - CW's batcher reporting each vote it accepts, own votes included, which is the voter's
//!   handoff to the batcher and so to locally assembled certificates (`observe`);
//! - CW's replay reporting each own vote it restores from the journal (`observe`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use bytes::Bytes;
use commonware_codec::{DecodeExt as _, Encode as _};
use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::types::{Activity, Vote};
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::sha256::Digest as Sha256Digest;
use commonware_p2p::Recipients;
use commonware_p2p::simulated::SplitOrigin;
use commonware_runtime::IoBuf;
use commonware_utils::channel::mpsc;
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::finality::Finalized;
use crate::network::{Channel, Sender};
use crate::node::Relay;

pub type D = Sha256Digest;

/// One signer's released votes in one view slot (chain, epoch, view). Proposals are kept as
/// their canonical encoding, so two encodings of one subject are one entry.
#[derive(Default)]
struct Slot {
    notarize: BTreeSet<Vec<u8>>,
    finalize: BTreeSet<Vec<u8>>,
    nullify: bool,
}

/// A D4 conflict: the same signer released both votes in one view slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub signer: u32,
    pub epoch: Epoch,
    pub view: View,
    pub rule: &'static str,
}

#[derive(Default)]
struct Inner {
    slots: BTreeMap<(u32, Epoch, View), Slot>,
    conflicts: Vec<Conflict>,
    /// (node, view) of each finalize released before its block was synced.
    unsynced_finalizes: Vec<(usize, View)>,
    /// Payloads each node has synced to its block store.
    synced: BTreeMap<usize, BTreeSet<D>>,
    /// Payloads each node has started to certify (store, then sync).
    certifying: BTreeMap<usize, BTreeSet<D>>,
    /// Votes each watched node sent on its vote channel, by (node, view).
    released: BTreeMap<(usize, View), u64>,
    /// Own votes judged at any observation point, by (node, view).
    judged: BTreeMap<(usize, View), u64>,
    /// Every finalization each node reported, in order.
    finalized: Vec<Finalized>,
    /// Every equivocation report any node's engine made, valid or not: (node, kind).
    evidence: Vec<(usize, &'static str)>,
    /// Each known block: (its view, its parent).
    parents: BTreeMap<D, (View, D)>,
    /// Every proposal the relay carried, not yet read into `parents`.
    proposals: Option<mpsc::UnboundedReceiver<(D, Bytes)>>,
}

/// Shared across every node of one run.
#[derive(Clone, Default)]
pub struct Ledger(Arc<Mutex<Inner>>);

impl Ledger {
    /// Wraps `node`'s vote channel so every vote it sends is judged at release (unless
    /// `judged` is false: the harness self-tests). Messages pass through unchanged.
    pub fn watch(
        &self,
        node: usize,
        (sender, receiver): Channel,
        judged: bool,
    ) -> (
        impl commonware_p2p::Sender<PublicKey = ValidatorKey>,
        crate::network::Receiver,
    ) {
        let ledger = self.clone();
        let (primary, _secondary) = Sender::split_with(
            sender,
            move |_: SplitOrigin, recipients: &Recipients<ValidatorKey>, message: &IoBuf| {
                if judged {
                    ledger.release(node, message.clone());
                }
                Some(recipients.clone())
            },
        );
        (primary, receiver)
    }

    /// Reads every block the relay carries, to learn its parent (mock contents are
    /// `(round, parent, nonce)`). The observer is a relay recipient no node uses.
    pub fn observe_relay(&self, relay: &Relay) {
        let observer = crate::committee::outsider(0x80);
        self.0.lock().proposals = Some(relay.register(observer));
    }

    /// Records a block a scenario made itself and sent outside the relay's broadcast to all.
    pub fn record_block(&self, digest: D, contents: &Bytes) {
        Self::learn(&mut self.0.lock(), digest, contents);
    }

    fn learn(inner: &mut Inner, digest: D, contents: &Bytes) {
        // Proposals the relay carries are made by the mock application or by scenarios, so
        // they always decode; anything else would be a harness bug.
        let (round, parent, _) =
            <(Round, D, u64)>::decode(contents.clone()).expect("mock block contents");
        inner.parents.insert(digest, (round.view(), parent));
    }

    /// Each known block: (its view, its parent).
    pub fn parents(&self) -> BTreeMap<D, (View, D)> {
        let mut inner = self.0.lock();
        let mut received = Vec::new();
        if let Some(proposals) = inner.proposals.as_mut() {
            while let Ok(proposal) = proposals.try_recv() {
                received.push(proposal);
            }
        }
        for (digest, contents) in received {
            Self::learn(&mut inner, digest, &contents);
        }
        inner.parents.clone()
    }

    /// What `node`'s engine reported, as it reports it: its own votes (`me` is its signer
    /// index), its finalizations, and any equivocation evidence.
    pub fn observe(&self, node: usize, me: u32, activity: &Activity<Scheme, D>) {
        let own = |signer: commonware_utils::Participant| signer.get() == me;
        match activity {
            Activity::Notarize(v) if own(v.attestation.signer) => {
                self.record(node, &Vote::Notarize(v.clone()));
            }
            Activity::Finalize(v) if own(v.attestation.signer) => {
                self.record(node, &Vote::Finalize(v.clone()));
            }
            Activity::Nullify(v) if own(v.attestation.signer) => {
                self.record(node, &Vote::Nullify(v.clone()));
            }
            Activity::Finalization(f) => {
                let entry = (node, f.proposal.round.view(), f.proposal.payload);
                self.0.lock().finalized.push(entry);
            }
            Activity::ConflictingNotarize(_) => self.evidence(node, "ConflictingNotarize"),
            Activity::ConflictingFinalize(_) => self.evidence(node, "ConflictingFinalize"),
            Activity::NullifyFinalize(_) => self.evidence(node, "NullifyFinalize"),
            _ => {}
        }
    }

    fn evidence(&self, node: usize, kind: &'static str) {
        self.0.lock().evidence.push((node, kind));
    }

    /// Every finalization each node reported.
    pub fn finalized(&self) -> Vec<Finalized> {
        self.0.lock().finalized.clone()
    }

    /// Every equivocation report, valid or not: (node, kind).
    pub fn raw_evidence(&self) -> Vec<(usize, &'static str)> {
        self.0.lock().evidence.clone()
    }

    /// Records that `node` has started to certify `payload`: to store, then sync, its block.
    pub fn certifying(&self, node: usize, payload: D) {
        self.0
            .lock()
            .certifying
            .entry(node)
            .or_default()
            .insert(payload);
    }

    /// The blocks `node` started to certify but has not synced.
    pub fn unfinished_certifications(&self, node: usize) -> BTreeSet<D> {
        let inner = self.0.lock();
        let synced = inner.synced.get(&node).cloned().unwrap_or_default();
        inner
            .certifying
            .get(&node)
            .map(|c| c.difference(&synced).copied().collect())
            .unwrap_or_default()
    }

    /// The blocks `node` has synced.
    pub fn synced_blocks(&self, node: usize) -> BTreeSet<D> {
        self.0.lock().synced.get(&node).cloned().unwrap_or_default()
    }

    /// Records that `node` has durably stored the block `payload`.
    pub fn synced(&self, node: usize, payload: D) {
        self.0
            .lock()
            .synced
            .entry(node)
            .or_default()
            .insert(payload);
    }

    /// Judges one vote `node` sent on its vote channel.
    pub fn release(&self, node: usize, message: IoBuf) {
        let Ok(vote) = Vote::<Scheme, D>::decode(message) else {
            // Honest nodes only send votes that decode; anything else is a harness bug.
            self.0.lock().conflicts.push(Conflict {
                signer: u32::MAX,
                epoch: Epoch::zero(),
                view: View::zero(),
                rule: "undecodable vote",
            });
            return;
        };
        let view = vote.view();
        *self.0.lock().released.entry((node, view)).or_default() += 1;
        self.record(node, &vote);
    }

    /// Judges one own vote of `node` at release: D4 against every vote its signer released
    /// before, and B3 for a finalize.
    fn record(&self, node: usize, vote: &Vote<Scheme, D>) {
        let mut inner = self.0.lock();
        let (signer, round) = match vote {
            Vote::Notarize(v) => (v.attestation.signer, v.proposal.round),
            Vote::Finalize(v) => (v.attestation.signer, v.proposal.round),
            Vote::Nullify(v) => (v.attestation.signer, v.round),
        };
        *inner.judged.entry((node, round.view())).or_default() += 1;
        if let Vote::Finalize(v) = vote {
            let synced = inner
                .synced
                .get(&node)
                .is_some_and(|s| s.contains(&v.proposal.payload));
            if !synced {
                inner.unsynced_finalizes.push((node, round.view()));
            }
        }
        let key = (signer.get(), round.epoch(), round.view());
        let slot = inner.slots.entry(key).or_default();
        let rule = match vote {
            Vote::Notarize(v) => {
                slot.notarize.insert(v.proposal.encode().to_vec());
                (slot.notarize.len() > 1).then_some("notarize, notarize")
            }
            Vote::Finalize(v) => {
                slot.finalize.insert(v.proposal.encode().to_vec());
                if slot.finalize.len() > 1 {
                    Some("finalize, finalize")
                } else {
                    slot.nullify.then_some("nullify, finalize")
                }
            }
            Vote::Nullify(_) => {
                slot.nullify = true;
                (!slot.finalize.is_empty()).then_some("nullify, finalize")
            }
        };
        if let Some(rule) = rule {
            inner.conflicts.push(Conflict {
                signer: key.0,
                epoch: key.1,
                view: key.2,
                rule,
            });
        }
    }

    /// Every D4 conflict released so far.
    pub fn conflicts(&self) -> Vec<Conflict> {
        self.0.lock().conflicts.clone()
    }

    /// Every finalize released before its block was synced (B3).
    pub fn unsynced_finalizes(&self) -> Vec<(usize, View)> {
        self.0.lock().unsynced_finalizes.clone()
    }

    /// Votes released by any node.
    pub fn released(&self) -> u64 {
        self.0.lock().released.values().sum()
    }

    /// How many votes `node` has sent on its vote channel, counting repeats.
    pub fn released_by(&self, node: usize) -> u64 {
        Self::count(&self.0.lock().released, node)
    }

    /// How many of `node`'s own votes were judged at any observation point.
    pub fn judged_by(&self, node: usize) -> u64 {
        Self::count(&self.0.lock().judged, node)
    }

    fn count(counts: &BTreeMap<(usize, View), u64>, node: usize) -> u64 {
        counts
            .iter()
            .filter(|((i, _), _)| *i == node)
            .map(|(_, count)| count)
            .sum()
    }

    /// The views in which `node`'s own votes were judged at any observation point.
    pub fn views_judged(&self, node: usize) -> Vec<View> {
        let inner = self.0.lock();
        inner
            .judged
            .keys()
            .filter(|(i, _)| *i == node)
            .map(|(_, v)| *v)
            .collect()
    }

    /// How many votes `node` has sent in `view`, counting repeats.
    pub fn released_at(&self, node: usize, view: View) -> u64 {
        self.0
            .lock()
            .released
            .get(&(node, view))
            .copied()
            .unwrap_or(0)
    }

    /// The views in which `node` sent a vote.
    pub fn views_voted(&self, node: usize) -> Vec<View> {
        self.0
            .lock()
            .released
            .keys()
            .filter(|(i, _)| *i == node)
            .map(|(_, view)| *view)
            .collect()
    }
}

/// The ledger's own judgments, so that a check that never trips cannot pass silently.
mod tests {
    use commonware_consensus::simplex::types::{Nullify, Vote};
    use commonware_consensus::types::Round;

    use super::*;
    use crate::committee::Validators;
    use crate::forge;
    use crate::harness::EPOCH;

    fn bytes(vote: Vote<Scheme, D>) -> IoBuf {
        IoBuf::from(vote.encode().to_vec())
    }

    /// The vote's encoding with one bit flipped in its signature: the same decoded subject.
    fn other_bytes(vote: Vote<Scheme, D>) -> IoBuf {
        let mut encoded = vote.encode().to_vec();
        let signature = encoded.len() - kestrel_crypto::composite::SIGNATURE_LEN;
        encoded[signature + 7] ^= 1;
        IoBuf::from(encoded)
    }

    /// Every D4 row is flagged, in either order; the two "never a conflict" cases are not.
    #[test]
    fn ledger_flags_exactly_d4() {
        let v = Validators::equal(4);
        let a = forge::proposal(EPOCH, 3, 2, b"A");
        let b = forge::proposal(EPOCH, 3, 2, b"B");
        let nullify = || {
            Vote::Nullify(
                Nullify::sign::<D>(&v.scheme(0), Round::new(EPOCH, View::new(3))).expect("nullify"),
            )
        };
        let notarize = |p| Vote::Notarize(forge::notarize(&v, 0, p));
        let finalize = |p| Vote::Finalize(forge::finalize(&v, 0, p));
        type Case = (&'static str, Vec<Vote<Scheme, D>>, bool);
        let cases: Vec<Case> = vec![
            (
                "notarize A, notarize B",
                vec![notarize(&a), notarize(&b)],
                true,
            ),
            (
                "finalize A, finalize B",
                vec![finalize(&a), finalize(&b)],
                true,
            ),
            ("nullify, finalize", vec![nullify(), finalize(&a)], true),
            ("finalize, nullify", vec![finalize(&a), nullify()], true),
            ("notarize, nullify", vec![notarize(&a), nullify()], false),
            (
                "same notarize twice",
                vec![notarize(&a), notarize(&a)],
                false,
            ),
            (
                "notarize and finalize of A",
                vec![notarize(&a), finalize(&a)],
                false,
            ),
        ];
        for (name, votes, conflict) in cases {
            let ledger = Ledger::default();
            ledger.synced(0, a.payload);
            ledger.synced(0, b.payload);
            for vote in votes {
                ledger.release(0, bytes(vote));
            }
            assert_eq!(!ledger.conflicts().is_empty(), conflict, "{name}");
        }

        // V10: one subject with other signature bytes is the same vote, not a conflict.
        let ledger = Ledger::default();
        ledger.synced(0, a.payload);
        for kind in [notarize(&a), finalize(&a)] {
            ledger.release(0, bytes(kind.clone()));
            ledger.release(0, other_bytes(kind));
        }
        assert!(ledger.conflicts().is_empty(), "same subject, other bytes");
        assert_eq!(ledger.released_by(0), 4, "every release was counted");
        assert_eq!(ledger.judged_by(0), 4, "every release was judged");
    }

    /// `observe` judges only the node's own votes, and records finalizations and raw evidence.
    #[test]
    fn ledger_observes_own_votes_only() {
        use commonware_consensus::simplex::types::{Activity, ConflictingNotarize};
        let v = Validators::equal(4);
        let a = forge::proposal(EPOCH, 3, 2, b"A");
        let b = forge::proposal(EPOCH, 3, 2, b"B");
        let ledger = Ledger::default();
        // Member 1's conflicting notarizes, seen by node 0: not node 0's votes.
        for p in [&a, &b] {
            ledger.observe(0, 0, &Activity::Notarize(forge::notarize(&v, 1, p)));
        }
        assert!(ledger.conflicts().is_empty());
        assert_eq!(ledger.judged_by(0), 0);
        // Node 0's own: judged.
        for p in [&a, &b] {
            ledger.observe(0, 0, &Activity::Notarize(forge::notarize(&v, 0, p)));
        }
        assert_eq!(ledger.conflicts().len(), 1);
        let evidence =
            ConflictingNotarize::new(forge::notarize(&v, 1, &a), forge::notarize(&v, 1, &b));
        ledger.observe(0, 0, &Activity::ConflictingNotarize(evidence));
        assert_eq!(ledger.raw_evidence(), vec![(0, "ConflictingNotarize")]);
        let finalization = forge::finalization(&v, 0..4, &a);
        ledger.observe(2, 2, &Activity::Finalization(finalization));
        assert_eq!(ledger.finalized(), vec![(2, View::new(3), a.payload)]);
    }

    /// B3: a finalize released before its block is synced is flagged; after, it is not.
    #[test]
    fn ledger_flags_finalize_before_sync() {
        let v = Validators::equal(4);
        let a = forge::proposal(EPOCH, 3, 2, b"A");
        let ledger = Ledger::default();
        ledger.release(0, bytes(Vote::Finalize(forge::finalize(&v, 0, &a))));
        assert_eq!(ledger.unsynced_finalizes(), vec![(0, View::new(3))]);
        ledger.synced(0, a.payload);
        ledger.release(0, bytes(Vote::Finalize(forge::finalize(&v, 0, &a))));
        assert_eq!(ledger.unsynced_finalizes().len(), 1);
    }
}
