//! Fixtures for the store's tests and, with the `test-utils` feature, for other crates' tests:
//! blocks with correct roots built from seeds, a test store and its commit steps.
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use super::*;
use crate::{
    history::batch_root,
    receipts::{self, Receipt},
    state::{Changes, Key, Layout, Record, record_key, scheme1},
};
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;

pub type Ctx = deterministic::Context;
pub type TestStore = Store<Ctx, EightCap, Sequential>;

pub fn layout(prefix: &str) -> Layout<EightCap, Sequential> {
    Layout {
        prefix: prefix.into(),
        translator: EightCap,
        strategy: Sequential,
    }
}

pub fn h(label: &str, i: u64) -> [u8; 32] {
    Sha256::hash(&[label.as_bytes(), &i.to_be_bytes()]).0
}

/// A finalization naming `block`, as a node passes the handover X's verified one (storage Y5):
/// CW's round and parent view, a coded commitment of CW's `COMMITMENT_SIZE` (100 bytes) whose
/// first digest is `block` and whose coding config is valid, and a one-signer certificate. Its signature is zeros: nothing in the
/// store verifies it.
pub fn finalization(block: &Digest) -> Vec<u8> {
    finalization_by(block, 1)
}

/// As [`finalization`], signed by all `n` members, at the largest round: 4 bytes under
/// `FINALIZATION_MAX` for 127 members, which allows k's varint 5 bytes.
pub fn finalization_by(block: &Digest, n: u32) -> Vec<u8> {
    use commonware_codec::{Encode as _, varint::UInt};
    use commonware_cryptography::certificate::Signers;
    use commonware_utils::Participant;
    use kestrel_consensus::{certificate::Certificate, key::VoteSignature};
    let mut bytes = [UInt(u64::MAX), UInt(u64::MAX), UInt(u64::MAX)]
        .iter()
        .flat_map(|v| v.encode())
        .collect::<Vec<u8>>();
    let mut payload = [0u8; 100];
    payload[..32].copy_from_slice(&block.0);
    // The coding config CW's decoder requires: one minimum and one extra shard.
    payload[96..].copy_from_slice(&[0, 1, 0, 1]);
    bytes.extend_from_slice(&payload);
    let certificate = Certificate {
        signers: Signers::new(n, (0..n).map(Participant::new)).unwrap(),
        signatures: vec![VoteSignature([0; kestrel_crypto::composite::SIGNATURE_LEN]); n as usize],
    };
    bytes.extend_from_slice(&certificate.encode());
    bytes
}

/// Account `i`'s hash: what a wallet asks a state proof for.
pub fn account(i: u64) -> Key {
    Key::new(h("account", i))
}

/// Account `i`'s balance-leaf key (execution spec A2): where its value is stored.
pub fn key(i: u64) -> Key {
    record_key(Record::Balance, &account(i))
}

/// Seed `s`'s changes: two balance updates, a new account and, for linear seeds from 3 on, a
/// delete of the account seed s − 3 added. Fork seeds (≥ 1,000) delete nothing.
pub fn changes(s: u64) -> Changes {
    let mut c = Changes::new();
    c.insert(key(s % 4), Some(h("balance", 1_000 + s).to_vec()));
    c.insert(key((s + 1) % 4), Some(h("balance", 2_000 + s).to_vec()));
    c.insert(key(100 + s), Some(h("balance", 3_000 + s).to_vec()));
    if (3..1_000).contains(&s) {
        c.insert(key(100 + s - 3), None);
    }
    c
}

/// Seed `s`'s receipts: `s % 5` of them, each starting with the provisional receipt's version
/// byte, 0x01 (wallet-trust, Receipt), so the wallet's encoder accepts them.
pub fn block_receipts(s: u64) -> Vec<Receipt> {
    (0..s % 5)
        .map(|j| {
            let seed = h("receipt", s * 16 + j);
            core::array::from_fn(|k| if k == 0 { 0x01 } else { seed[k % 32] })
        })
        .collect()
}

/// A HeaderV1 prefix with the given roots, padded with zeros to `len` bytes; the other fields
/// are fixed per height, `tx_root` included. For a header with no block body (backfill).
pub fn header_bytes(
    height: u64,
    parent: &Digest,
    roots: (&Digest, &Digest, &Digest),
    len: usize,
) -> Vec<u8> {
    block_header(height, parent, &Digest::from(h("tx", height)), roots, len)
}

/// As [`header_bytes`], with the `tx_root` a block's body commits to ([`body_root`]).
pub fn block_header(
    height: u64,
    parent: &Digest,
    tx_root: &Digest,
    roots: (&Digest, &Digest, &Digest),
    len: usize,
) -> Vec<u8> {
    let (receipts_root, state_root, history_root) = roots;
    let mut b = vec![0x01];
    b.extend_from_slice(&h("chain", 0));
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&0u64.to_be_bytes());
    b.extend_from_slice(&(1_000 * height).to_be_bytes());
    b.extend_from_slice(&parent.0);
    b.extend_from_slice(&tx_root.0);
    b.extend_from_slice(&receipts_root.0);
    b.extend_from_slice(&state_root.0);
    b.extend_from_slice(&history_root.0);
    b.extend_from_slice(&[0; 32]);
    assert_eq!(b.len(), HEADER_PREFIX);
    b.resize(len, 0);
    b
}

/// One block for [`build_custom`]: its parent's index, contents and header length.
pub struct Spec {
    pub parent: usize,
    pub changes: Changes,
    pub receipts: Vec<Receipt>,
    pub header_len: usize,
}

impl Spec {
    pub fn seeded(parent: usize, seed: u64) -> Self {
        Self {
            parent,
            changes: changes(seed),
            receipts: block_receipts(seed),
            header_len: HEADER_PREFIX,
        }
    }
}

/// Builds a tree of blocks with correct roots: `specs[i] = (parent index, seed)`; entry 0 is
/// genesis. Roots come from a separate reference State and History under prefix `label`.
pub async fn build(ctx: &Ctx, label: &'static str, specs: &[(usize, u64)]) -> Vec<Block> {
    let specs = specs.iter().map(|&(p, s)| Spec::seeded(p, s)).collect();
    build_custom(ctx, label, specs).await
}

/// As [`build`], with any contents; `specs[0]` is genesis (its parent is ignored).
pub async fn build_custom(ctx: &Ctx, label: &'static str, specs: Vec<Spec>) -> Vec<Block> {
    let l = layout(label);
    let mut specs = specs.into_iter();
    let genesis_spec = specs.next().unwrap();
    let state = State::create(ctx.child("ref_state"), &l, &genesis_spec.changes)
        .await
        .unwrap();
    let history = History::init(ctx.child("ref_history"), label, Sequential)
        .await
        .unwrap();
    let genesis = Block {
        header: block_header(
            0,
            &Digest::from([0; 32]),
            &body_root(&genesis_spec.changes, &genesis_spec.receipts),
            (
                &receipts::root(&genesis_spec.receipts),
                &scheme1(&state.root()),
                &history.root().unwrap(),
            ),
            genesis_spec.header_len,
        ),
        changes: genesis_spec.changes,
        receipts: genesis_spec.receipts,
    };
    let mut state_batches = vec![None];
    let mut history_batches = vec![history.stage(None, &block_digest(&genesis.header))];
    let mut heights = vec![0];
    let mut blocks = vec![genesis];
    for spec in specs {
        let p = spec.parent;
        let sb = state
            .stage(state_batches[p].as_ref(), &spec.changes)
            .await
            .unwrap();
        let (leaves, history_root) = batch_root(&history_batches[p]).unwrap();
        assert_eq!(leaves, heights[p] + 1);
        let header = block_header(
            heights[p] + 1,
            &block_digest(&blocks[p].header),
            &body_root(&spec.changes, &spec.receipts),
            (
                &receipts::root(&spec.receipts),
                &scheme1(&sb.root()),
                &history_root,
            ),
            spec.header_len,
        );
        history_batches.push(history.stage(Some(&history_batches[p]), &block_digest(&header)));
        state_batches.push(Some(sb));
        heights.push(heights[p] + 1);
        blocks.push(Block {
            header,
            changes: spec.changes,
            receipts: spec.receipts,
        });
    }
    blocks
}

/// Genesis and `n` blocks in a line.
pub fn linear(n: u64) -> Vec<(usize, u64)> {
    (0..=n).map(|i| (i.saturating_sub(1) as usize, i)).collect()
}

pub fn digest(b: &Block) -> Digest {
    block_digest(&b.header)
}

pub fn header(b: &Block) -> Header {
    Header::decode(&b.header).unwrap()
}

/// Certifies `b`, whose parent's state is held, and expects success.
pub async fn certify(store: TestStore, b: &Block) -> TestStore {
    let (store, verdict) = store.certify(b.clone(), Vec::new()).await.unwrap();
    assert_eq!(verdict.unwrap(), digest(b));
    store
}

pub async fn certify_all(mut store: TestStore, blocks: &[Block]) -> TestStore {
    for b in blocks {
        store = certify(store, b).await;
    }
    store
}

/// Delivers a finalized block (G5) and expects it committed.
pub async fn deliver(store: TestStore, b: &Block) -> TestStore {
    let (store, verdict) = store.deliver(b.clone()).await.unwrap();
    assert!(verdict.is_ok());
    assert_eq!(store.published().tip().header, header(b));
    store
}

/// Certifies and delivers `blocks` in order, each committing from its cached state.
pub async fn extend(mut store: TestStore, blocks: &[Block]) -> TestStore {
    for b in blocks {
        store = certify(store, b).await;
        store = deliver(store, b).await;
    }
    store
}

pub fn tip_height(store: &TestStore) -> u64 {
    store.published().tip().header.height
}

pub fn run<F, Fut>(f: F) -> Fut::Output
where
    F: FnOnce(Ctx) -> Fut,
    Fut: Future,
{
    deterministic::Runner::default().start(f)
}
