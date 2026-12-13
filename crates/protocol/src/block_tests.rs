//! Header, block and digest tests (protocol P1, P2, P4) and the `protocol-block.json` vector.

use crate::{
    alloc_count::allocations,
    block::{BLOCK_MAX, Block, BlockError, CONTEXT_MAX, MAX_TXS, context_digest, tx_root},
    fixtures::{CHAIN, hex, spending, transfer, tx_ctx, unhex},
    header::{HEADER_M1, HEADER_MAX, Header, HeaderError, HeaderM1},
    tx::{TX_MAX, TX_MIN, Transaction, TxError},
};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_storage::bmt;
use serde_json::{Value as Json, json};

const VECTOR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/protocol-block.json");
/// Opaque context bytes: the protocol crate never reads them (kestrel-consensus does).
const CONTEXT: [u8; 100] = [0xc0; 100];
/// Offsets in an encoded block.
const HEADER_LEN_AT: usize = 0;
const CONTEXT_LEN_AT: usize = 2 + HEADER_M1;
/// With the 100-byte context.
const TX_COUNT_AT: usize = CONTEXT_LEN_AT + 2 + CONTEXT.len();
const TX_LEN_AT: usize = TX_COUNT_AT + 4;

fn header(context: &[u8], txs: &[Transaction]) -> HeaderM1 {
    HeaderM1 {
        chain_id: CHAIN,
        height: 7,
        epoch: 0,
        timestamp_ms: 1_765_000_000_000,
        parent: Digest::from([0x11; 32]),
        tx_root: tx_root(txs),
        receipts_root: Digest::from([0x22; 32]),
        state_root: Digest::from([0x33; 32]),
        history_root: Digest::from([0x44; 32]),
        next_committee: Digest::from([0; 32]),
        context_digest: context_digest(context),
    }
}

fn block(context: &[u8], txs: Vec<Transaction>) -> Block {
    Block {
        header: header(context, &txs),
        context: context.to_vec(),
        txs,
    }
}

fn set(mut bytes: Vec<u8>, at: usize, value: &[u8]) -> Vec<u8> {
    bytes[at..at + value.len()].copy_from_slice(value);
    bytes
}

#[test]
fn header_m1_round_trips_and_matches_the_v1_reader() {
    let h = header(&CONTEXT, &[]);
    let bytes = h.encode();
    assert_eq!(bytes.len(), 281);
    assert_eq!(HeaderM1::decode(&bytes), Ok(h));
    let v1 = Header::decode(&bytes).unwrap();
    assert_eq!(
        (v1.height, v1.parent, v1.receipts_root, v1.state_root),
        (h.height, h.parent, h.receipts_root, h.state_root)
    );
    assert_eq!(
        (v1.history_root, v1.next_committee, v1.digest),
        (h.history_root, h.next_committee, h.digest())
    );
}

#[test]
fn header_m1_layout_rejected() {
    let bytes = header(&CONTEXT, &[]).encode();
    assert_eq!(
        HeaderM1::decode(&set(bytes.to_vec(), 0, &[2])),
        Err(HeaderError::Version(2))
    );
    for len in [0, 280, 282, HEADER_MAX] {
        let mut b = bytes.to_vec();
        b.resize(len, 0);
        assert_eq!(HeaderM1::decode(&b), Err(HeaderError::Length(len)));
    }
}

#[test]
fn empty_block_round_trips() {
    for context in [&CONTEXT[..], &[]] {
        let b = block(context, Vec::new());
        let bytes = b.encode().unwrap();
        assert_eq!(bytes.len(), 2 + HEADER_M1 + 2 + context.len() + 4);
        assert_eq!(Block::decode(&bytes), Ok(b));
    }
}

#[test]
fn max_txs_is_392() {
    assert_eq!(MAX_TXS, 392);
    assert_eq!(
        MAX_TXS,
        (BLOCK_MAX - 2 - HEADER_MAX - 2 - CONTEXT_MAX - 4) / (TX_MIN + 4)
    );
}

/// `MAX_TXS` transfers with a `CONTEXT_MAX` context fit `BLOCK_MAX`; one more transaction, a
/// longer context or a block over `BLOCK_MAX` is refused by the encoder too.
#[test]
fn max_block_round_trips() {
    let full = block(&[0xc0; CONTEXT_MAX], vec![transfer(false); MAX_TXS]);
    let bytes = full.encode().unwrap();
    assert!(bytes.len() <= BLOCK_MAX);
    assert_eq!(Block::decode(&bytes), Ok(full.clone()));
    let mut over = full.clone();
    over.txs.push(transfer(false));
    assert_eq!(over.encode(), Err(BlockError::TxCount(MAX_TXS + 1)));
    let mut long = full;
    long.context.push(0);
    assert_eq!(
        long.encode(),
        Err(BlockError::ContextLength(CONTEXT_MAX + 1))
    );
    let keyed = block(&CONTEXT, vec![transfer(true); MAX_TXS]);
    assert!(matches!(keyed.encode(), Err(BlockError::TooLong(_))));
}

/// A block of exactly `BLOCK_MAX` bytes is read: 390 transfers, two with first-send keys and a
/// 459-byte context.
#[test]
fn exact_block_max_round_trips() {
    let mut txs = vec![transfer(false); MAX_TXS - 2];
    txs.extend([transfer(true), transfer(true)]);
    let b = block(&[0xc0; 459], txs);
    let bytes = b.encode().unwrap();
    assert_eq!(bytes.len(), BLOCK_MAX);
    assert_eq!(Block::decode(&bytes), Ok(b));
}

/// P2: each length is refused on its value, before anything is allocated for it. The
/// transaction decoder allocates nothing at all.
#[test]
fn lengths_bounded_before_allocation() {
    let one = block(&CONTEXT, vec![transfer(false)]).encode().unwrap();
    let cases = [
        (
            set(one.clone(), HEADER_LEN_AT, &1_025u16.to_be_bytes()),
            BlockError::HeaderLength(1_025),
        ),
        (
            set(one.clone(), CONTEXT_LEN_AT, &1_537u16.to_be_bytes()),
            BlockError::ContextLength(1_537),
        ),
        (
            set(one.clone(), TX_COUNT_AT, &u32::MAX.to_be_bytes()),
            BlockError::TxCount(u32::MAX as usize),
        ),
        (
            set(one.clone(), TX_LEN_AT, &8_193u32.to_be_bytes()),
            BlockError::TxLength {
                index: 0,
                len: 8_193,
            },
        ),
    ];
    for (bytes, expected) in cases {
        let (got, allocated) = allocations(|| Block::decode(&bytes));
        assert_eq!(got, Err(expected));
        assert_eq!(allocated, 0, "{expected:?}");
    }
    let over = vec![0; BLOCK_MAX + 1];
    let (got, allocated) = allocations(|| Block::decode(&over));
    assert_eq!(
        (got, allocated),
        (Err(BlockError::TooLong(BLOCK_MAX + 1)), 0)
    );
    let payload_len_max = set(transfer(false).encode(), 124, &u32::MAX.to_be_bytes());
    for bytes in [
        transfer(false).encode(),
        transfer(true).encode(),
        payload_len_max,
    ] {
        let (_, allocated) = allocations(|| Transaction::decode(&bytes));
        assert_eq!(allocated, 0);
    }
}

/// The framed `tx_len` must be the transaction's own length: a frame one byte longer or shorter
/// is malformed, never resynchronized.
#[test]
fn tx_len_must_match_transaction() {
    let one = block(&CONTEXT, vec![transfer(false)]).encode().unwrap();
    let mut longer = set(one.clone(), TX_LEN_AT, &(TX_MIN as u32 + 1).to_be_bytes());
    longer.push(0);
    assert_eq!(
        Block::decode(&longer),
        Err(BlockError::Tx {
            index: 0,
            error: TxError::Trailing(1)
        })
    );
    // A frame of exactly `TX_MAX` is read, and its transaction refused for the padding.
    let mut padded = one[..TX_LEN_AT].to_vec();
    padded.extend_from_slice(&(TX_MAX as u32).to_be_bytes());
    padded.extend_from_slice(&transfer(false).encode());
    padded.resize(TX_LEN_AT + 4 + TX_MAX, 0);
    assert_eq!(
        Block::decode(&padded),
        Err(BlockError::Tx {
            index: 0,
            error: TxError::Trailing(TX_MAX - TX_MIN)
        })
    );
    let mut shorter = set(one, TX_LEN_AT, &(TX_MIN as u32 - 1).to_be_bytes());
    shorter.pop();
    assert!(matches!(
        Block::decode(&shorter),
        Err(BlockError::Tx {
            index: 0,
            error: TxError::Truncated { .. }
        })
    ));
}

#[test]
fn trailing_byte_rejected() {
    for txs in [Vec::new(), vec![transfer(false)]] {
        let mut bytes = block(&CONTEXT, txs).encode().unwrap();
        bytes.push(0);
        assert_eq!(Block::decode(&bytes), Err(BlockError::Trailing(1)));
    }
}

/// Every proper prefix of a block is refused.
#[test]
fn every_truncation_rejected() {
    let bytes = block(&CONTEXT, vec![transfer(true)]).encode().unwrap();
    for len in 0..bytes.len() {
        assert!(Block::decode(&bytes[..len]).is_err(), "{len}");
    }
}

#[test]
fn block_layout_rejected() {
    let one = block(&CONTEXT, vec![transfer(false), transfer(false)])
        .encode()
        .unwrap();
    assert_eq!(
        Block::decode(&set(one.clone(), 2, &[2])),
        Err(BlockError::Header(HeaderError::Version(2)))
    );
    assert_eq!(
        Block::decode(&set(one.clone(), TX_COUNT_AT, &393u32.to_be_bytes())),
        Err(BlockError::TxCount(393))
    );
    let second = TX_LEN_AT + 4 + TX_MIN + 4;
    assert_eq!(
        Block::decode(&set(one, second, &[2])),
        Err(BlockError::Tx {
            index: 1,
            error: TxError::Version(2)
        })
    );
}

/// A block's header is read alone, as `decode` reads it: whatever follows it, and over
/// `BLOCK_MAX` or with a malformed header it is refused as `decode` refuses it.
#[test]
fn header_read_alone() {
    let b = block(&CONTEXT, vec![transfer(false), transfer(false)]);
    let bytes = b.encode().unwrap();
    assert_eq!(Block::read_header(&bytes), Ok(b.header));
    let second = TX_LEN_AT + 4 + TX_MIN + 4;
    let malformed_body = set(bytes.clone(), second, &[2]);
    assert!(Block::decode(&malformed_body).is_err());
    assert_eq!(Block::read_header(&malformed_body), Ok(b.header));
    let mut too_long = bytes.clone();
    too_long.resize(BLOCK_MAX + 1, 0);
    for bad in [set(bytes.clone(), 2, &[2]), bytes[..100].to_vec(), too_long] {
        assert!(Block::decode(&bad).is_err());
        assert_eq!(Block::read_header(&bad).err(), Block::decode(&bad).err());
    }
}

/// P4: the context is bound through `context_digest`, so another context is another digest.
#[test]
fn context_changes_digest() {
    let a = block(&CONTEXT, vec![transfer(false)]);
    let b = block(&[0xc1; 100], a.txs.clone());
    assert_ne!(a.digest(), b.digest());
    assert_eq!(
        context_digest(&CONTEXT),
        Sha256::hash(&[b"KESTREL-CONTEXT".as_slice(), &CONTEXT])
    );
    assert_eq!(
        a.digest(),
        Sha256::hash(&[b"KESTREL-BLOCK".as_slice(), &a.header.encode()])
    );
}

/// P4: `tx_root` hashes exact bytes, so a second signature over the same M (one ID) gives another
/// root and another block digest.
#[test]
fn signature_bytes_change_digest() {
    let tx = transfer(false);
    let mut resigned = tx.clone();
    resigned.signature = spending().sign(&tx_ctx(), &tx.message()).unwrap();
    assert_eq!(tx.id(), resigned.id());
    let (a, b) = (block(&CONTEXT, vec![tx]), block(&CONTEXT, vec![resigned]));
    assert_ne!(a.header.tx_root, b.header.tx_root);
    assert_ne!(a.digest(), b.digest());
}

/// `tx_root` is Commonware's BMT over `H("KESTREL-TX-BYTES", transaction)`, in block order.
#[test]
fn tx_root_is_bmt_of_tagged_bytes() {
    let (a, b) = (transfer(false), transfer(true));
    let leaf = Sha256::hash(&[b"KESTREL-TX-BYTES".as_slice(), &a.encode()]);
    let tree_root = Sha256::hash(&[&0u32.to_be_bytes(), &leaf.0]);
    assert_eq!(
        tx_root(std::slice::from_ref(&a)),
        Sha256::hash(&[&1u32.to_be_bytes(), &tree_root.0])
    );
    assert_eq!(tx_root(&[]), bmt::Builder::<Sha256>::new(0).build().root());
    assert_ne!(tx_root(&[a.clone(), b.clone()]), tx_root(&[b, a]));
}

/// The vector's MAX_TXS block: the one-transfer block's transaction `MAX_TXS` times, under a
/// `CONTEXT_MAX` context of 0xc0 and that block's header with `tx_root` and `context_digest`
/// recomputed.
fn max_block(one: &Block) -> Block {
    let context = vec![0xc0; CONTEXT_MAX];
    let txs = vec![one.txs[0].clone(); MAX_TXS];
    let header = HeaderM1 {
        tx_root: tx_root(&txs),
        context_digest: context_digest(&context),
        ..one.header
    };
    Block {
        header,
        context,
        txs,
    }
}

fn valid_entry(name: &str, b: &Block) -> Json {
    json!({
        "name": name,
        "block": hex(&b.encode().unwrap()),
        "digest": hex(&b.digest().0),
        "tx_root": hex(&b.header.tx_root.0),
        "context_digest": hex(&b.header.context_digest.0),
    })
}

fn max_entry(b: &Block) -> Json {
    let bytes = b.encode().unwrap();
    json!({
        "tx_count": b.txs.len(),
        "bytes": bytes.len(),
        "sha256": hex(&Sha256::hash(&[bytes.as_slice()]).0),
        "digest": hex(&b.digest().0),
        "tx_root": hex(&b.header.tx_root.0),
    })
}

fn rejections(empty: &[u8], one: &[u8]) -> Vec<(&'static str, Vec<u8>)> {
    let mut longer = set(one.to_vec(), TX_LEN_AT, &(TX_MIN as u32 + 1).to_be_bytes());
    longer.push(0);
    let mut shorter = set(one.to_vec(), TX_LEN_AT, &(TX_MIN as u32 - 1).to_be_bytes());
    shorter.pop();
    let mut trailing = one.to_vec();
    trailing.push(0);
    vec![
        (
            "header-len-280",
            set(empty.to_vec(), 0, &280u16.to_be_bytes()),
        ),
        (
            "header-len-1025",
            set(empty.to_vec(), 0, &1_025u16.to_be_bytes()),
        ),
        ("header-version-2", set(empty.to_vec(), 2, &[2])),
        (
            "context-len-1537",
            set(empty.to_vec(), CONTEXT_LEN_AT, &1_537u16.to_be_bytes()),
        ),
        (
            "tx-count-393",
            set(one.to_vec(), TX_COUNT_AT, &393u32.to_be_bytes()),
        ),
        (
            "tx-count-max",
            set(one.to_vec(), TX_COUNT_AT, &u32::MAX.to_be_bytes()),
        ),
        (
            "tx-len-8193",
            set(one.to_vec(), TX_LEN_AT, &(TX_MAX as u32 + 1).to_be_bytes()),
        ),
        ("tx-len-one-longer", longer),
        ("tx-len-one-shorter", shorter),
        ("tx-version-2", set(one.to_vec(), TX_LEN_AT + 4, &[2])),
        ("trailing-byte", trailing),
        ("truncated", one[..one.len() - 1].to_vec()),
    ]
}

fn block_vector() -> Json {
    let empty = block(&CONTEXT, Vec::new());
    let one = block(&CONTEXT, vec![transfer(false)]);
    let (e, o) = (empty.encode().unwrap(), one.encode().unwrap());
    let rejected: Vec<Json> = rejections(&e, &o)
        .into_iter()
        .map(|(name, bytes)| {
            let error = Block::decode(&bytes).unwrap_err();
            json!({ "name": name, "block": hex(&bytes), "error": format!("{error:?}") })
        })
        .collect();
    json!({
        "description": "Protocol spec P1, P2, P4: blocks with their digest, tx_root and \
            context_digest. The context is 100 opaque bytes of 0xc0 (kestrel-protocol never reads \
            it; kestrel-consensus checks it is canonical). max_txs is the one-transfer block's \
            transaction MAX_TXS (392) times, under a CONTEXT_MAX (1,536) context of 0xc0 and the \
            one-transfer header with tx_root and context_digest recomputed; it gives its length, \
            the SHA-256 of its bytes and its digest. Then one rejection per rule, with the \
            decoder's error.",
        "valid": [valid_entry("empty", &empty), valid_entry("one-transfer", &one)],
        "max_txs": max_entry(&max_block(&one)),
        "rejected": rejected,
    })
}

/// Every valid entry decodes, re-encodes to itself and has its digest and roots; the max block
/// rebuilt from the stored one-transfer block matches; every rejection gives its error.
#[test]
fn vectors_match() {
    let stored: Json = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
    let valid = stored["valid"].as_array().unwrap();
    assert_eq!(valid.len(), 2);
    let mut blocks = Vec::new();
    for v in valid {
        let bytes = unhex(v["block"].as_str().unwrap());
        let b = Block::decode(&bytes).unwrap();
        assert_eq!(b.encode().unwrap(), bytes);
        assert_eq!(valid_entry(v["name"].as_str().unwrap(), &b), *v);
        assert_eq!(b.header.tx_root, tx_root(&b.txs));
        assert_eq!(b.header.context_digest, context_digest(&b.context));
        blocks.push(b);
    }
    assert_eq!(max_entry(&max_block(&blocks[1])), stored["max_txs"]);
    let rejected = stored["rejected"].as_array().unwrap();
    let expected = rejections(&blocks[0].encode().unwrap(), &blocks[1].encode().unwrap());
    assert_eq!(rejected.len(), expected.len());
    for (r, (name, bytes)) in rejected.iter().zip(expected) {
        assert_eq!(r["name"], name);
        assert_eq!(unhex(r["block"].as_str().unwrap()), bytes, "{name}");
        let got = Block::decode(&bytes).unwrap_err();
        assert_eq!(format!("{got:?}"), r["error"].as_str().unwrap(), "{name}");
    }
}

#[test]
#[ignore = "regenerates vectors/protocol-block.json; run only with a spec change"]
fn regenerate_vectors() {
    std::fs::write(
        VECTOR,
        serde_json::to_string_pretty(&block_vector()).unwrap() + "\n",
    )
    .unwrap();
}
