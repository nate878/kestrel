//! What every node released, judged as it is released (consensus spec "Checked in every
//! scenario"): votes that conflict under the signer spec's D4 table, and finalize votes
//! released before their block was synced (B3). Also every finalization each node reported and
//! every block's parent, for the M3 chain check (`finality.rs`), and the raw evidence reports.
//!
//! A node's own votes are observed at three places, so no path out of the voter is missed:
//! - its vote sender, as the voter sends each vote (`watch`). CW's `publish_vote` enqueues the
//!   vote to its batcher and then calls this send, with no await between, so a vote is judged
//!   at the instant it is enqueued: before any rate limit, mailbox overflow or block sync;
//! - CW's batcher reporting each vote it accepts, own votes included, which is the voter's
//!   handoff to the batcher and so to locally assembled certificates (`observe`);
//! - CW's replay reporting each own vote it restores from the journal (`observe`).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;
use std::time::SystemTime;

use bytes::Bytes;
use commonware_codec::{DecodeExt as _, Encode as _};
use commonware_consensus::Viewable as _;
use commonware_consensus::simplex::types::{Activity, Certificate, Vote};
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::Digest;
use commonware_cryptography::sha256::Digest as Sha256Digest;
use commonware_runtime::IoBuf;
use commonware_utils::sync::Mutex;
use kestrel_consensus::scheme::Scheme;

use crate::finality::Finalized;
use crate::network::Receiver;
use crate::node::Relay;
use crate::observer::Watched;

/// The mock application's payload: a block digest.
pub type D = Sha256Digest;

/// A consensus payload, which names one block.
pub trait Payload: Digest {
    /// The digest of the block it names: the key of the M3 chain check.
    fn block(&self) -> D;
}

/// The mock application's payload is the block digest itself.
impl Payload for D {
    fn block(&self) -> D {
        *self
    }
}

/// Whether `node`'s storage durably holds the block of `payload`, finalized in `view`, at this
/// instant: B3's check on a stack whose block store the harness does not write (the coded
/// stack, `coded/durable.rs`).
pub type Durable<P> = Arc<dyn Fn(usize, View, &P) -> bool + Send + Sync>;

/// Reads the parents of blocks learned since the last call: (block, (its view, its parent)).
type ParentSource = Box<dyn FnMut() -> Vec<(D, (View, D))> + Send>;

/// One signer's released votes in one view slot (chain, epoch, view). Proposals are kept as
/// their canonical encoding, so two encodings of one subject are one entry.
#[derive(Default)]
struct Slot {
    notarize: BTreeSet<Vec<u8>>,
    finalize: BTreeSet<Vec<u8>>,
    nullify: bool,
}

/// The votes one signer released in one view: notarized and finalized proposals, by encoding,
/// and whether it nullified.
pub type Sent = (BTreeSet<Vec<u8>>, BTreeSet<Vec<u8>>, bool);

/// A D4 conflict: the same signer released both votes in one view slot.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Conflict {
    pub signer: u32,
    pub epoch: Epoch,
    pub view: View,
    pub rule: &'static str,
}

struct Inner<P: Digest> {
    slots: BTreeMap<(u32, Epoch, View), Slot>,
    conflicts: Vec<Conflict>,
    /// (node, view) of each finalize released before its block was synced.
    unsynced_finalizes: Vec<(usize, View)>,
    /// The block store crash point a node halted at, with the block it was storing (H5).
    halted_block: Option<(usize, &'static str, P)>,
    /// The run's clock, when a scenario times sends; never carried across runs.
    clock: Option<Box<dyn Fn() -> SystemTime + Send>>,
    /// When each node first sent a vote in each view, while the clock is set.
    first_sent: BTreeMap<(usize, View), SystemTime>,
    /// Payloads each node has synced to its block store.
    synced: BTreeMap<usize, BTreeSet<P>>,
    /// Payloads each node has started to certify (store, then sync).
    certifying: BTreeMap<usize, BTreeSet<P>>,
    /// Per node, the blocks whose write has started (`writing`).
    writing: BTreeMap<usize, BTreeSet<P>>,
    /// Votes each watched node sent on its vote channel, by (node, view).
    released: BTreeMap<(usize, View), u64>,
    /// Own votes judged at any observation point, by (node, view).
    judged: BTreeMap<(usize, View), u64>,
    /// Every finalization each node reported, in order.
    finalized: Vec<Finalized<P>>,
    /// Every certificate each node's voter reported, in order: (node, certificate, whether it
    /// is a notarization reported as certified).
    certificates: Vec<(usize, Certificate<Scheme, P>, bool)>,
    /// Every equivocation report any node's engine made, valid or not: (node, kind).
    evidence: Vec<(usize, &'static str)>,
    /// Each known block, by block digest: (its view, its parent).
    parents: BTreeMap<D, (View, D)>,
    /// Where parents not yet read into `parents` come from (the mock relay).
    proposals: Option<ParentSource>,
    /// B3's probe of a node's storage, in place of `synced`, when set.
    durable: Option<Durable<P>>,
}

impl<P: Digest> Default for Inner<P> {
    fn default() -> Self {
        Self {
            slots: BTreeMap::new(),
            conflicts: Vec::new(),
            unsynced_finalizes: Vec::new(),
            halted_block: None,
            clock: None,
            first_sent: BTreeMap::new(),
            synced: BTreeMap::new(),
            certifying: BTreeMap::new(),
            writing: BTreeMap::new(),
            released: BTreeMap::new(),
            judged: BTreeMap::new(),
            finalized: Vec::new(),
            certificates: Vec::new(),
            evidence: Vec::new(),
            parents: BTreeMap::new(),
            proposals: None,
            durable: None,
        }
    }
}

/// Shared across every node of one run. `P` is the consensus payload: the mock application's
/// block digest, or the coded stack's commitment.
pub struct Ledger<P: Digest = D>(Arc<Mutex<Inner<P>>>);

impl<P: Digest> Clone for Ledger<P> {
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<P: Digest> Default for Ledger<P> {
    fn default() -> Self {
        Self(Arc::new(Mutex::new(Inner::default())))
    }
}

impl Ledger<D> {
    /// Reads every block the relay carries, to learn its parent (mock contents are
    /// `(round, parent, nonce)`). The observer is a relay recipient no node uses.
    pub fn observe_relay(&self, relay: &Relay) {
        let observer = crate::committee::outsider(0x80);
        let mut proposals = relay.register(observer);
        self.0.lock().proposals = Some(Box::new(move || {
            let mut learned = Vec::new();
            while let Ok((digest, contents)) = proposals.try_recv() {
                learned.push((digest, Self::parent_of(&contents)));
            }
            learned
        }));
    }

    /// Records a block a scenario made itself and sent outside the relay's broadcast to all.
    pub fn record_block(&self, digest: D, contents: &Bytes) {
        self.record_parent(digest, Self::parent_of(contents));
    }

    fn parent_of(contents: &Bytes) -> (View, D) {
        // Proposals the relay carries are made by the mock application or by scenarios, so
        // they always decode; anything else would be a harness bug.
        let (round, parent, _) =
            <(Round, D, u64)>::decode(contents.clone()).expect("mock block contents");
        (round.view(), parent)
    }
}

impl<P: Digest> Ledger<P> {
    /// Wraps `node`'s vote sender so every vote is judged as the voter sends it (unless
    /// `judged` is false: the harness self-tests). Messages pass through unchanged.
    pub fn watch<S>(
        &self,
        node: usize,
        (sender, receiver): (S, Receiver),
        judged: bool,
    ) -> (Watched<S, P>, Receiver) {
        let watched = Watched {
            inner: sender,
            ledger: self.clone(),
            node,
            judged,
        };
        (watched, receiver)
    }

    /// Records a block's view and parent, by block digest (the coded stack, as its leader
    /// builds it).
    pub fn record_parent(&self, block: D, parent: (View, D)) {
        self.0.lock().parents.insert(block, parent);
    }

    /// Each known block: (its view, its parent).
    pub fn parents(&self) -> BTreeMap<D, (View, D)> {
        let mut inner = self.0.lock();
        let learned = inner
            .proposals
            .as_mut()
            .map(|source| source())
            .unwrap_or_default();
        inner.parents.extend(learned);
        inner.parents.clone()
    }

    /// What `node`'s engine reported, as it reports it: its own votes (`me` is its signer
    /// index), its finalizations, and any equivocation evidence.
    pub fn observe(&self, node: usize, me: u32, activity: &Activity<Scheme, P>) {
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
                let mut inner = self.0.lock();
                inner.finalized.push(entry);
                let certificate = Certificate::Finalization(f.clone());
                inner.certificates.push((node, certificate, false));
            }
            Activity::Notarization(n) => {
                self.certificate(node, Certificate::Notarization(n.clone()), false)
            }
            Activity::Certification(n) => {
                self.certificate(node, Certificate::Notarization(n.clone()), true)
            }
            Activity::Nullification(n) => {
                self.certificate(node, Certificate::Nullification(n.clone()), false)
            }
            Activity::ConflictingNotarize(_) => self.evidence(node, "ConflictingNotarize"),
            Activity::ConflictingFinalize(_) => self.evidence(node, "ConflictingFinalize"),
            Activity::NullifyFinalize(_) => self.evidence(node, "NullifyFinalize"),
            _ => {}
        }
    }

    fn certificate(&self, node: usize, certificate: Certificate<Scheme, P>, certified: bool) {
        self.0
            .lock()
            .certificates
            .push((node, certificate, certified));
    }

    /// Every certificate `node`'s voter reported, in order, with whether it is a notarization
    /// reported as certified.
    pub fn certificates_of(&self, node: usize) -> Vec<(Certificate<Scheme, P>, bool)> {
        let inner = self.0.lock();
        inner
            .certificates
            .iter()
            .filter(|(i, _, _)| *i == node)
            .map(|(_, c, certified)| (c.clone(), *certified))
            .collect()
    }

    fn evidence(&self, node: usize, kind: &'static str) {
        self.0.lock().evidence.push((node, kind));
    }

    /// Every finalization each node reported.
    pub fn finalized(&self) -> Vec<Finalized<P>> {
        self.0.lock().finalized.clone()
    }

    /// Every equivocation report, valid or not: (node, kind).
    pub fn raw_evidence(&self) -> Vec<(usize, &'static str)> {
        self.0.lock().evidence.clone()
    }

    /// Records that `node` has started to certify `payload`: to store, then sync, its block.
    pub fn certifying(&self, node: usize, payload: P) {
        self.0
            .lock()
            .certifying
            .entry(node)
            .or_default()
            .insert(payload);
    }

    /// The blocks `node` started to certify but has not synced.
    pub fn unfinished_certifications(&self, node: usize) -> BTreeSet<P> {
        let inner = self.0.lock();
        let synced = inner.synced.get(&node).cloned().unwrap_or_default();
        inner
            .certifying
            .get(&node)
            .map(|c| c.difference(&synced).copied().collect())
            .unwrap_or_default()
    }

    /// Records that `node` started writing the block `payload` to its block store.
    pub fn writing(&self, node: usize, payload: P) {
        self.0
            .lock()
            .writing
            .entry(node)
            .or_default()
            .insert(payload);
    }

    /// The blocks `node` started to write but has not synced.
    pub fn unfinished_writes(&self, node: usize) -> BTreeSet<P> {
        let inner = self.0.lock();
        let synced = inner.synced.get(&node).cloned().unwrap_or_default();
        inner
            .writing
            .get(&node)
            .map(|w| w.difference(&synced).copied().collect())
            .unwrap_or_default()
    }

    /// Times every later send by `clock`, the current run's; `None` stops timing, so the ledger
    /// can be carried into another run.
    pub fn set_clock(&self, clock: Option<Box<dyn Fn() -> SystemTime + Send>>) {
        self.0.lock().clock = clock;
    }

    /// When `node` first sent a vote in a view past `view`, while the clock was set.
    pub fn first_sent_after(&self, node: usize, view: View) -> Option<SystemTime> {
        let inner = self.0.lock();
        inner
            .first_sent
            .iter()
            .filter(|((i, v), _)| *i == node && *v > view)
            .map(|(_, t)| *t)
            .min()
    }

    /// Records that `node` halted at the block store's crash `point` while storing `payload`.
    pub fn halted_block(&self, node: usize, point: &'static str, payload: P) {
        self.0.lock().halted_block = Some((node, point, payload));
    }

    /// The block store crash point a node halted at since the last call, with its block.
    pub fn take_halted_block(&self) -> Option<(usize, &'static str, P)> {
        self.0.lock().halted_block.take()
    }

    /// Replaces the blocks `node` holds synced with `durable`, read from its storage after a
    /// power loss, so B3 judges its later finalizes against what survived.
    pub fn replace_synced(&self, node: usize, durable: BTreeSet<P>) {
        self.0.lock().synced.insert(node, durable);
    }

    /// Every vote `signer` released, by view: the proposals it notarized and finalized, by
    /// encoding, and whether it nullified.
    pub fn sent_by(&self, signer: u32) -> BTreeMap<View, Sent> {
        let inner = self.0.lock();
        inner
            .slots
            .iter()
            .filter(|((s, _, _), _)| *s == signer)
            .map(|((_, _, view), slot)| {
                let sent = (slot.notarize.clone(), slot.finalize.clone(), slot.nullify);
                (*view, sent)
            })
            .collect()
    }

    /// The blocks `node` has synced.
    pub fn synced_blocks(&self, node: usize) -> BTreeSet<P> {
        self.0.lock().synced.get(&node).cloned().unwrap_or_default()
    }

    /// Records that `node` has durably stored the block `payload`.
    pub fn synced(&self, node: usize, payload: P) {
        self.0
            .lock()
            .synced
            .entry(node)
            .or_default()
            .insert(payload);
    }

    /// Judges B3 with `probe` of each node's storage at release, instead of `synced`.
    pub fn set_durable(&self, probe: Durable<P>) {
        self.0.lock().durable = Some(probe);
    }

    /// Judges one vote `node` sent on its vote channel.
    pub fn release(&self, node: usize, message: IoBuf) {
        let Ok(vote) = Vote::<Scheme, P>::decode(message) else {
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
        {
            let mut inner = self.0.lock();
            *inner.released.entry((node, view)).or_default() += 1;
            if let Some(now) = inner.clock.as_ref().map(|clock| clock()) {
                inner.first_sent.entry((node, view)).or_insert(now);
            }
        }
        self.record(node, &vote);
    }

    /// Judges one own vote of `node` at release: D4 against every vote its signer released
    /// before, and B3 for a finalize: by the probe, if one is set, else by `synced`.
    fn record(&self, node: usize, vote: &Vote<Scheme, P>) {
        // The probe reads storage, so it runs outside the lock.
        let probe = self.0.lock().durable.clone();
        let durable = match (vote, probe) {
            (Vote::Finalize(v), Some(probe)) => Some(probe(node, v.view(), &v.proposal.payload)),
            _ => None,
        };
        let mut inner = self.0.lock();
        let (signer, round) = match vote {
            Vote::Notarize(v) => (v.attestation.signer, v.proposal.round),
            Vote::Finalize(v) => (v.attestation.signer, v.proposal.round),
            Vote::Nullify(v) => (v.attestation.signer, v.round),
        };
        *inner.judged.entry((node, round.view())).or_default() += 1;
        if let Vote::Finalize(v) = vote {
            let synced = durable.unwrap_or_else(|| {
                inner
                    .synced
                    .get(&node)
                    .is_some_and(|s| s.contains(&v.proposal.payload))
            });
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

    /// Whether `signer` released a notarize in `view` of `epoch`.
    pub fn notarized(&self, signer: u32, epoch: Epoch, view: View) -> bool {
        let inner = self.0.lock();
        inner
            .slots
            .get(&(signer, epoch, view))
            .is_some_and(|slot| !slot.notarize.is_empty())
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
#[path = "ledger_tests.rs"]
mod tests;
