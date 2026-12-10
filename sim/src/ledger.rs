//! What every node released to the network, judged as it leaves (consensus spec "Checked in
//! every scenario"): votes that conflict under the signer spec's D4 table, and finalize votes
//! released before their block was synced (B3).

use std::collections::{BTreeMap, BTreeSet};
use std::sync::Arc;

use commonware_codec::{DecodeExt as _, Encode as _};
use commonware_consensus::simplex::types::Vote;
use commonware_consensus::types::{Epoch, View};
use commonware_cryptography::sha256::Digest as Sha256Digest;
use commonware_p2p::Recipients;
use commonware_p2p::simulated::SplitOrigin;
use commonware_runtime::IoBuf;
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;

use crate::network::{Channel, Sender};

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
    /// Votes seen leaving each watched node, by (node, view).
    released: BTreeMap<(usize, View), u64>,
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
        let mut inner = self.0.lock();
        let (signer, round) = match &vote {
            Vote::Notarize(v) => (v.attestation.signer, v.proposal.round),
            Vote::Finalize(v) => (v.attestation.signer, v.proposal.round),
            Vote::Nullify(v) => (v.attestation.signer, v.round),
        };
        *inner.released.entry((node, round.view())).or_default() += 1;
        if let Vote::Finalize(v) = &vote {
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
        let rule = match &vote {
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

    /// How many votes `node` has released, counting repeats.
    pub fn released_by(&self, node: usize) -> u64 {
        let inner = self.0.lock();
        inner
            .released
            .iter()
            .filter(|((i, _), _)| *i == node)
            .map(|(_, count)| count)
            .sum()
    }

    /// How many votes `node` has released in `view`, counting repeats.
    pub fn released_at(&self, node: usize, view: View) -> u64 {
        self.0
            .lock()
            .released
            .get(&(node, view))
            .copied()
            .unwrap_or(0)
    }

    /// The views in which `node` released a vote.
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
