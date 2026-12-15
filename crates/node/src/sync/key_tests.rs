//! The sync channel's keys and values: their codec and the frame bound (decision 0053, D-1, D-3).

use super::key::*;
use crate::channels::SYNC_REPLY_MAX;
use commonware_codec::{DecodeExt as _, Encode as _, EncodeSize as _};
use commonware_cryptography::sha256::Digest;
use commonware_resolver::p2p::max_message_size;
use commonware_storage::{
    merkle::{Location, MAX_PINNED_NODES, Proof},
    qmdb::any::ordered::variable::Operation,
    qmdb::sync::{Request, Response, max_response_size},
};
use commonware_utils::NZU64;
use kestrel_execution::state::{FETCH_BATCH, Family, OP_MAX, Offer, Witness};
use kestrel_execution::store::{BACKFILL_BATCH, FINALIZATION_MAX, MAX_RECEIPTS, Retained};
use kestrel_protocol::header::HEADER_MAX;
use kestrel_protocol::receipts::RECEIPT_BYTES;

fn digest(byte: u8) -> Digest {
    Digest::from([byte; 32])
}

/// The widest offer: the largest header, a witness with a partial chunk, the largest
/// finalization.
fn widest_tip() -> Tip {
    Tip {
        header: vec![7; HEADER_MAX],
        offer: Offer {
            root: digest(1),
            ops_root: digest(2),
            witness: Witness {
                grafted_root: digest(3),
                pending_chunk_digest: Default::default(),
                partial_chunk: Some((u64::MAX, digest(4))),
            },
            range: 0..u64::MAX,
            last: Response::Operations {
                proof: Proof {
                    leaves: Location::new(1 << 40),
                    inactive_peaks: 0,
                    digests: vec![digest(5); 122],
                },
                operations: vec![Operation::Commit(None, Location::new(7))],
            },
        },
        finalization: vec![9; FINALIZATION_MAX],
    }
}

fn widest_block() -> Retained {
    Retained {
        header: vec![5; HEADER_MAX],
        receipts: vec![[6; RECEIPT_BYTES]; MAX_RECEIPTS],
    }
}

/// D-1: every key, and every value kind, decodes to what was encoded; a key outside the
/// wire's ranges is refused.
#[test]
fn sync_keys_round_trip() {
    let request = Request::<Family>::Operations {
        size: Location::new(1_000),
        start: Location::new(256),
        max_ops: NZU64!(FETCH_BATCH),
    };
    let boundary = Request::<Family>::Boundary {
        size: Location::new(1_000),
        start: Location::new(256),
    };
    for key in [
        Key::Offer,
        Key::State(request),
        Key::State(boundary),
        Key::Pins(12_000),
        Key::Blocks {
            top: 70_000,
            count: 256,
        },
    ] {
        let bytes = key.encode();
        assert_eq!(bytes.len(), key.encode_size());
        assert_eq!(Key::decode(bytes).unwrap(), key);
    }
    for count in [0, 257] {
        let bytes = Key::Blocks { top: 1, count }.encode();
        assert!(Key::decode(bytes).is_err(), "count {count}");
    }
    assert!(Key::decode(bytes::Bytes::from_static(&[4u8])).is_err());

    let tip = widest_tip();
    let decoded = Tip::decode(tip.encode()).unwrap();
    assert_eq!(decoded.encode(), tip.encode());
    let mut backwards = widest_tip();
    let (start, end) = (5, 4);
    backwards.offer.range = start..end;
    assert!(Tip::decode(backwards.encode()).is_err());

    let pins = Pins(vec![digest(8); MAX_PINNED_NODES]);
    assert_eq!(Pins::decode(pins.encode()).unwrap(), pins);
    assert!(Pins::decode(Pins(vec![digest(8); MAX_PINNED_NODES + 1]).encode()).is_err());

    let blocks = Blocks(vec![widest_block(); 3]);
    assert_eq!(Blocks::decode(blocks.encode()).unwrap(), blocks);
    assert!(Blocks::decode(Blocks(vec![]).encode()).is_err());
    let mut over = widest_block();
    over.receipts.push([6; RECEIPT_BYTES]);
    assert!(Blocks::decode(Blocks(vec![over]).encode()).is_err());
}

/// D-3: every reply fits the sync frame in the resolver's framing. `FETCH_BATCH` is the largest
/// count whose CW bound fits; an offer, the most pins and the widest block fit. (A request fits
/// the request bound at compile time.) A blocks reply is cut to [`VALUE_MAX`] by the server
/// (`blocks_reply_cut_to_fit`).
#[test]
fn largest_sync_reply_fits_the_channel() {
    let state = |n: u64| max_response_size::<Family, Digest>(n as usize, OP_MAX);
    assert!(state(FETCH_BATCH) <= VALUE_MAX);
    assert!(state(FETCH_BATCH + 1) > VALUE_MAX);
    assert_eq!(max_message_size::<Key>(VALUE_MAX), SYNC_REPLY_MAX);

    // An offer with the widest last commit CW's bound allows (D-8).
    let tip = widest_tip();
    let widest_last = max_response_size::<Family, Digest>(1, OP_MAX);
    assert!(tip.encode_size() - tip.offer.last.encode_size() + widest_last <= VALUE_MAX);
    assert!(Pins(vec![digest(0); MAX_PINNED_NODES]).encode_size() <= VALUE_MAX);
    assert!(Blocks(vec![widest_block()]).encode_size() <= VALUE_MAX);
    // The widest blocks reply the server could assemble is cut, never sent whole.
    assert!(Blocks(vec![widest_block(); BACKFILL_BATCH]).encode_size() > VALUE_MAX);
}
