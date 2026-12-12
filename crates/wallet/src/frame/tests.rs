//! The proof request and reply frames (wallet-trust, Proof request and reply; B1) and the
//! wallet's matching of replies to requests (wallet checks 1–4).

use super::*;
use crate::proof::{Error, fixtures::*};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::Supervisor as _;

fn digest(b: u8) -> Digest {
    Digest::from([b; 32])
}

fn state_request(id: u32, held: Digest, account: u64) -> Request {
    Request {
        id,
        held,
        query: Query::State {
            account: key(account),
        },
    }
}

fn receipt_request(id: u32, held: Digest, height: u64, index: u32) -> Request {
    Request {
        id,
        held,
        query: Query::Receipt { height, index },
    }
}

fn status(id: u32, status: Status) -> Reply {
    Reply { id, status }
}

fn proof_reply(id: u32, proof: Vec<u8>, bundle: Option<Bundle>) -> Reply {
    status(id, Status::Proof { proof, bundle })
}

fn bundle(header_len: usize, committee: Option<usize>, finalization: usize) -> Bundle {
    Bundle {
        header: header(9, &digest(1), &digest(2), header_len),
        committee: committee.map(|len| vec![7; len]),
        finalization: vec![9; finalization],
    }
}

/// The cap is the largest reply for 127 members and the largest proof, rounded up.
#[test]
fn reply_cap_derivation() {
    assert_eq!(COMMITTEE_RECORD_MAX, 171_977);
    assert_eq!(FINALIZATION_MAX, 315_627);
    assert_eq!(PROOF_MAX, 72 + 16_384);
    assert_eq!(REPLY_LARGEST, 505_102);
    assert_eq!(REPLY_MAX, 512 * 1_024);
}

/// Both request kinds encode to their exact sizes and decode back.
#[test]
fn requests_round_trip_at_exact_sizes() {
    for (request, len) in [
        (state_request(7, digest(0), 3), 70),
        (receipt_request(u32::MAX, digest(5), u64::MAX, 2), 50),
    ] {
        let frame = request.encode();
        assert_eq!(frame.len(), len);
        assert!(frame.len() <= REQUEST_MAX);
        assert_eq!(Request::decode(&frame), Ok(request));
    }
    assert_eq!(state_request(1, digest(0), 3).named_anchor(), None);
    assert_eq!(
        state_request(1, digest(4), 3).named_anchor(),
        Some(&digest(4))
    );
}

/// P2: a frame with no `id` to answer is dropped: shorter than 5 bytes, or another version.
#[test]
fn short_or_foreign_request_dropped() {
    let frame = receipt_request(7, digest(0), 4, 0).encode();
    for len in 0..5 {
        assert_eq!(Request::decode(&frame[..len]), Err(RequestError::Dropped));
    }
    for version in [0x00, 0x02, 0xff] {
        let mut foreign = frame.clone();
        foreign[0] = version;
        assert_eq!(Request::decode(&foreign), Err(RequestError::Dropped));
    }
}

/// P2: every other malformed frame is answered `invalid` with its `id`.
#[test]
fn malformed_request_answered_invalid() {
    let invalid = Err(RequestError::Invalid { id: 7 });
    let state = state_request(7, digest(0), 3).encode();
    let receipt = receipt_request(7, digest(0), 4, 0).encode();
    let mut cases = vec![
        state[..5].to_vec(),
        state[..69].to_vec(),
        receipt[..49].to_vec(),
    ];
    let mut longer = state.clone();
    longer.push(0);
    cases.push(longer);
    let mut longer = receipt.clone();
    longer.push(0);
    cases.push(longer);
    // Each kind at the other's length, and an unknown kind.
    let mut swapped = state.clone();
    swapped[37] = 1;
    cases.push(swapped);
    let mut swapped = receipt.clone();
    swapped[37] = 0;
    cases.push(swapped);
    for kind in [2, 0xff] {
        let mut unknown = state.clone();
        unknown[37] = kind;
        cases.push(unknown);
    }
    for case in cases {
        assert_eq!(Request::decode(&case), invalid, "{} bytes", case.len());
    }
}

/// Every status and bundle shape encodes and decodes exactly; statuses 1–3 are 6 bytes, and
/// the largest reply is within the cap.
#[test]
fn replies_round_trip() {
    for s in [Status::Invalid, Status::Expired, Status::Busy] {
        let reply = status(9, s);
        let frame = reply.encode(Kind::Receipt).unwrap();
        assert_eq!(frame.len(), 6);
        assert_eq!(Reply::decode(&frame, Kind::Receipt), Ok(reply));
    }
    let largest = proof_reply(
        1,
        vec![1; PROOF_MAX],
        Some(bundle(1_024, Some(COMMITTEE_RECORD_MAX), FINALIZATION_MAX)),
    );
    let frame = largest.encode(Kind::State).unwrap();
    assert_eq!(frame.len(), REPLY_LARGEST);
    assert_eq!(Reply::decode(&frame, Kind::State), Ok(largest));
    for reply in [
        proof_reply(2, vec![1; 300], None),
        proof_reply(3, vec![], Some(bundle(249, None, 0))),
        proof_reply(4, vec![1; 8_192], Some(bundle(300, Some(0), 2_000))),
    ] {
        let frame = reply.encode(Kind::Receipt).unwrap();
        assert_eq!(Reply::decode(&frame, Kind::Receipt), Ok(reply));
    }
}

/// B1: the whole frame is checked against the cap before anything is read, and each length
/// field against its bound before its bytes are.
#[test]
fn reply_over_cap_rejected_before_decoding() {
    let mut over = proof_reply(1, vec![1; 100], None)
        .encode(Kind::State)
        .unwrap();
    over.resize(REPLY_MAX + 1, 0);
    assert!(matches!(
        Reply::decode(&over, Kind::State),
        Err(Error::TooLarge { what: "reply", .. })
    ));
    assert_eq!(Reply::id(&over), None);
    let mut pending = Outstanding::default();
    pending.send(1, state_request(1, digest(0), 3)).unwrap();
    assert_eq!(pending.receive(&1, &over), Received::Dropped);

    // A receipt proof's bound is 8,192 bytes; a state proof's 16,456.
    let receipt = proof_reply(1, vec![1; 8_193], None);
    assert!(receipt.encode(Kind::Receipt).is_err());
    let frame = receipt.encode(Kind::State).unwrap();
    assert!(matches!(
        Reply::decode(&frame, Kind::Receipt),
        Err(Error::TooLarge { what: "proof", .. })
    ));
    // A length field past its bound is refused before its bytes are read: none follow.
    let mut frame = vec![VERSION, 0, 0, 0, 1, 0];
    frame.extend_from_slice(&(PROOF_MAX as u32 + 1).to_be_bytes());
    assert!(matches!(
        Reply::decode(&frame, Kind::State),
        Err(Error::TooLarge { what: "proof", .. })
    ));
    let mut frame = vec![VERSION, 0, 0, 0, 1, 0, 0, 0, 0, 0, 1];
    frame.extend_from_slice(&1_025u16.to_be_bytes());
    assert!(matches!(
        Reply::decode(&frame, Kind::State),
        Err(Error::TooLarge {
            what: "anchor header",
            ..
        })
    ));
    let mut frame = proof_reply(1, vec![], Some(bundle(249, Some(0), 0)))
        .encode(Kind::State)
        .unwrap();
    let at = frame.len() - 4;
    frame[at..].copy_from_slice(&(COMMITTEE_RECORD_MAX as u32 + 1).to_be_bytes());
    assert!(matches!(
        Reply::decode(&frame, Kind::State),
        Err(Error::TooLarge {
            what: "committee record",
            ..
        })
    ));
    let mut frame = proof_reply(1, vec![], Some(bundle(249, None, 0)))
        .encode(Kind::State)
        .unwrap();
    frame.resize(frame.len() + FINALIZATION_MAX + 1, 0);
    assert!(matches!(
        Reply::decode(&frame, Kind::State),
        Err(Error::TooLarge {
            what: "finalization",
            ..
        })
    ));
}

/// Exact decoding: unknown statuses and flags, a short header and trailing bytes are refused.
#[test]
fn malformed_replies_refused() {
    let six = status(5, Status::Busy).encode(Kind::State).unwrap();
    let mut cases = Vec::new();
    for (at, value) in [(0, 2), (5, 4)] {
        let mut frame = six.clone();
        frame[at] = value;
        cases.push(frame);
    }
    let mut trailing = six.clone();
    trailing.push(0);
    cases.push(trailing);
    let omitted = proof_reply(5, vec![1; 10], None)
        .encode(Kind::State)
        .unwrap();
    let mut flag = omitted.clone();
    *flag.last_mut().unwrap() = 2;
    cases.push(flag);
    let mut trailing = omitted.clone();
    trailing.push(0);
    cases.push(trailing);
    cases.push(omitted[..omitted.len() - 1].to_vec());
    let present = proof_reply(5, vec![], Some(bundle(249, None, 0)))
        .encode(Kind::State)
        .unwrap();
    let mut short_header = present.clone();
    short_header[11..13].copy_from_slice(&248u16.to_be_bytes());
    cases.push(short_header);
    let mut committee_flag = present.clone();
    *committee_flag.last_mut().unwrap() = 2;
    cases.push(committee_flag);
    for case in cases {
        assert!(Reply::decode(&case, Kind::State).is_err(), "{case:?}");
    }
}

/// Matching: only the peer asked, for an outstanding `id`.
#[test]
fn reply_from_other_peer_or_unknown_id_dropped() {
    let mut pending = Outstanding::default();
    pending.send(1u8, state_request(7, digest(0), 3)).unwrap();
    let busy = status(7, Status::Busy).encode(Kind::State).unwrap();
    assert_eq!(pending.receive(&2, &busy), Received::Dropped);
    let other = status(8, Status::Busy).encode(Kind::State).unwrap();
    assert_eq!(pending.receive(&1, &other), Received::Dropped);
    assert_eq!(
        pending.receive(&1, &[0x02, 0, 0, 0, 7, 3]),
        Received::Dropped
    );
    assert_eq!(
        pending.receive(&1, &busy),
        Received::Answered(state_request(7, digest(0), 3), Ok(Answer::Busy))
    );
}

/// A reply retires its request: a duplicate, or a reply after a timeout, is dropped; an `id`
/// is never reused within a command.
#[test]
fn duplicate_and_late_replies_dropped() {
    let mut pending = Outstanding::default();
    assert!(
        pending
            .send(1u8, receipt_request(1, digest(0), 4, 0))
            .is_some()
    );
    assert!(
        pending
            .send(2u8, receipt_request(2, digest(0), 4, 0))
            .is_some()
    );
    assert!(
        pending
            .send(2u8, receipt_request(1, digest(0), 5, 0))
            .is_none()
    );
    let expired = status(1, Status::Expired).encode(Kind::Receipt).unwrap();
    assert!(matches!(
        pending.receive(&1, &expired),
        Received::Answered(_, Ok(Answer::Expired))
    ));
    assert_eq!(pending.receive(&1, &expired), Received::Dropped);
    pending.expire(&2, 2);
    let late = status(2, Status::Invalid).encode(Kind::Receipt).unwrap();
    assert_eq!(pending.receive(&2, &late), Received::Dropped);
    // Neither an answered nor a timed-out `id` is reused, to any peer.
    for (peer, id) in [(1u8, 1), (2, 2), (3, 1)] {
        assert!(
            pending
                .send(peer, receipt_request(id, digest(0), 4, 0))
                .is_none()
        );
    }
    // A malformed reply still retires its request.
    assert!(
        pending
            .send(3u8, receipt_request(3, digest(0), 4, 0))
            .is_some()
    );
    let malformed = [VERSION, 0, 0, 0, 3, 9];
    assert!(matches!(
        pending.receive(&3, &malformed),
        Received::Answered(_, Err(Reject::Malformed(_)))
    ));
    assert_eq!(pending.receive(&3, &malformed), Received::Dropped);
}

fn answer(request: Request, reply: Reply) -> Result<Answer, Reject> {
    let mut pending = Outstanding::default();
    let frame = reply.encode(request.query.kind()).unwrap();
    pending.send(0u8, request).unwrap();
    match pending.receive(&0, &frame) {
        Received::Answered(_, answer) => answer,
        Received::Dropped => unreachable!("the reply answers the request"),
    }
}

/// A state proof answers only the account asked for.
#[test]
fn state_proof_for_other_account_rejected() {
    run(|ctx| async move {
        let (proof, _) = state_proof(ctx.child("s"), "frame", &[1, 2, 3], 3).await;
        let bytes = proof.encode().unwrap();
        let reply = proof_reply(1, bytes.clone(), Some(bundle(249, None, 10)));
        assert_eq!(
            answer(state_request(1, digest(0), 1), reply.clone()),
            Err(Reject::OtherAccount)
        );
        assert_eq!(
            answer(state_request(1, digest(0), 3), reply),
            Ok(Answer::State {
                proof: Box::new(proof),
                anchor: AnchorRef::Sent(bundle(249, None, 10)),
            })
        );
    });
}

/// A receipt proof answers only the block and receipt index asked for.
#[test]
fn receipt_reply_for_other_block_or_index_rejected() {
    let (proof, _) = kind0(9, 1);
    let reply = proof_reply(1, proof.encode().unwrap(), Some(bundle(249, None, 10)));
    for (height, index) in [(9, 0), (9, 2), (8, 1)] {
        assert_eq!(
            answer(receipt_request(1, digest(0), height, index), reply.clone()),
            Err(Reject::OtherReceipt)
        );
    }
    assert!(matches!(
        answer(receipt_request(1, digest(0), 9, 1), reply),
        Ok(Answer::Receipt { .. })
    ));
}

/// A proof of the other kind than asked is refused.
#[test]
fn reply_of_other_kind_rejected() {
    run(|ctx| async move {
        let (state, _) = state_proof(ctx.child("s"), "kind", &[1, 2, 3], 3).await;
        let (receipt, _) = kind0(9, 1);
        let as_state = proof_reply(1, receipt.encode().unwrap(), None);
        assert!(matches!(
            answer(state_request(1, digest(4), 3), as_state),
            Err(Reject::Malformed(_))
        ));
        let as_receipt = proof_reply(1, state.encode().unwrap(), None);
        assert!(matches!(
            answer(receipt_request(1, digest(4), 9, 1), as_receipt),
            Err(Reject::Malformed(_))
        ));
    });
}

/// An omitted bundle is taken only for a request that named an anchor, and then only as that
/// anchor, which the caller must still hold as accepted and usable (E4, E6).
#[test]
fn omitted_bundle_needs_named_usable_anchor() {
    let (proof, _) = kind0(9, 1);
    let bytes = proof.encode().unwrap();
    assert_eq!(
        answer(
            receipt_request(1, digest(0), 9, 1),
            proof_reply(1, bytes.clone(), None)
        ),
        Err(Reject::UnnamedOmission)
    );
    assert_eq!(
        answer(
            receipt_request(1, digest(6), 9, 1),
            proof_reply(1, bytes.clone(), None)
        ),
        Ok(Answer::Receipt {
            proof: Box::new(proof.clone()),
            anchor: AnchorRef::Held(digest(6)),
        })
    );
    // A bundle sent although an anchor was named is the anchor to check.
    let sent = bundle(249, Some(19), 10);
    assert_eq!(
        answer(
            receipt_request(1, digest(6), 9, 1),
            proof_reply(1, bytes, Some(sent.clone()))
        ),
        Ok(Answer::Receipt {
            proof: Box::new(proof),
            anchor: AnchorRef::Sent(sent),
        })
    );
}
