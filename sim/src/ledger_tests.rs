//! The ledger's own judgments, so that a check that never trips cannot pass silently.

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
        let ledger = Ledger::<D>::default();
        ledger.synced(0, a.payload);
        ledger.synced(0, b.payload);
        for vote in votes {
            ledger.release(0, bytes(vote));
        }
        assert_eq!(!ledger.conflicts().is_empty(), conflict, "{name}");
    }

    // V10: one subject with other signature bytes is the same vote, not a conflict.
    let ledger = Ledger::<D>::default();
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
    let ledger = Ledger::<D>::default();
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
    let evidence = ConflictingNotarize::new(forge::notarize(&v, 1, &a), forge::notarize(&v, 1, &b));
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
    let ledger = Ledger::<D>::default();
    ledger.release(0, bytes(Vote::Finalize(forge::finalize(&v, 0, &a))));
    assert_eq!(ledger.unsynced_finalizes(), vec![(0, View::new(3))]);
    ledger.synced(0, a.payload);
    ledger.release(0, bytes(Vote::Finalize(forge::finalize(&v, 0, &a))));
    assert_eq!(ledger.unsynced_finalizes().len(), 1);
}
