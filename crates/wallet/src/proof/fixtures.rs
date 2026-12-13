//! Proofs built by the node's own stores (kestrel-execution) on Commonware's deterministic
//! runtime, for the verifier tests and the published vectors.

use super::{Anchor, Body, ReceiptProof, StateProof};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;
use kestrel_execution::{
    history::History,
    state::{Changes, Key, Layout, Record, State, Value, record_key},
};
use kestrel_protocol::{
    header::{HEADER_PREFIX, Header, block_digest},
    receipts::{self, Receipt},
    state::scheme1,
};

pub(crate) type Ctx = deterministic::Context;

pub(crate) fn run<F, Fut, T>(f: F) -> T
where
    F: FnOnce(Ctx) -> Fut,
    Fut: Future<Output = T>,
{
    deterministic::Runner::default().start(f)
}

pub(crate) fn h(label: &str, i: u64) -> [u8; 32] {
    Sha256::hash(&[label.as_bytes(), &i.to_be_bytes()]).0
}

/// Account `i`'s hash.
pub(crate) fn key(i: u64) -> Key {
    Key::new(h("account", i))
}

/// Account `i`'s balance-leaf key (execution spec A2). Keys sort by this hash, so neighbours
/// are found by sorting.
pub(crate) fn leaf(i: u64) -> Key {
    record_key(Record::Balance, &key(i))
}

/// Account `i`'s provisional 32-byte balance leaf.
pub(crate) fn value(i: u64) -> Value {
    h("balance", i).to_vec()
}

/// A state holding exactly the accounts `ids`, created as genesis (one batch).
pub(crate) async fn state(ctx: Ctx, prefix: &str, ids: &[u64]) -> State<Ctx, EightCap, Sequential> {
    let changes: Changes = ids.iter().map(|&i| (leaf(i), Some(value(i)))).collect();
    state_with(ctx, prefix, &changes).await
}

/// A state holding exactly `changes`, created as genesis (one batch).
pub(crate) async fn state_with(
    ctx: Ctx,
    prefix: &str,
    changes: &Changes,
) -> State<Ctx, EightCap, Sequential> {
    let layout = Layout {
        prefix: prefix.into(),
        translator: EightCap,
        strategy: Sequential,
    };
    State::create(ctx.child("state"), &layout, changes)
        .await
        .unwrap()
}

/// A proof for `account` from a state holding `ids`, and the `state_root` it verifies against.
pub(crate) async fn state_proof(
    ctx: Ctx,
    prefix: &str,
    ids: &[u64],
    account: u64,
) -> (StateProof, Digest) {
    let s = state(ctx, prefix, ids).await;
    let k = leaf(account);
    let body = if ids.contains(&account) {
        let (proof, value) = s.prove_present(&k).await.unwrap();
        Body::Present { value, proof }
    } else {
        Body::Absent(s.prove_absent(&k).await.unwrap())
    };
    let root = s.root();
    (
        StateProof {
            account: key(account),
            qmdb_root: root,
            body,
        },
        scheme1(&root),
    )
}

/// Receipt `i`: version 0x01, then every byte from `h("receipt", i)`, repeated.
pub(crate) fn receipt(i: u64) -> Receipt {
    let seed = h("receipt", i);
    core::array::from_fn(|j| if j == 0 { 0x01 } else { seed[j % 32] })
}

/// Block `height`'s receipts: `height % 5 + 1` of them.
pub(crate) fn block_receipts(height: u64) -> Vec<Receipt> {
    (0..height % 5 + 1)
        .map(|j| receipt(height * 16 + j))
        .collect()
}

/// A HeaderV1 prefix (wallet-trust offsets) carrying the given roots, padded to `len` bytes.
pub(crate) fn header(
    height: u64,
    receipts_root: &Digest,
    history_root: &Digest,
    len: usize,
) -> Vec<u8> {
    let mut b = vec![0x01];
    b.extend_from_slice(&h("chain", 0));
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&0u64.to_be_bytes());
    b.extend_from_slice(&height.wrapping_mul(1_000).to_be_bytes());
    b.extend_from_slice(&h("parent", height));
    b.extend_from_slice(&h("tx", height));
    b.extend_from_slice(&receipts_root.0);
    b.extend_from_slice(&h("state", height));
    b.extend_from_slice(&history_root.0);
    b.extend_from_slice(&[0; 32]);
    assert_eq!(b.len(), HEADER_PREFIX);
    b.resize(len, 0);
    b
}

/// A kind-0 proof of receipt `index` of a block at `height`, which is itself the anchor.
pub(crate) fn kind0(height: u64, index: u32) -> (ReceiptProof, Header) {
    let rs = block_receipts(height);
    let bytes = header(
        height,
        &receipts::root(&rs),
        &Digest::from(h("history", height)),
        HEADER_PREFIX,
    );
    let anchor = Header::decode(&bytes).unwrap();
    let proof = ReceiptProof {
        receipt: rs[index as usize],
        index,
        branch: receipts::proof(&rs, index).unwrap(),
        header: bytes,
        anchor: Anchor::Itself,
    };
    (proof, anchor)
}

/// A kind-1 proof of receipt `index` of block `height`, through the history MMR of an anchor at
/// `anchor_height`: blocks 0 … anchor_height − 1 are chained, leaf i their block digest. Each
/// call needs its own storage `prefix`.
pub(crate) async fn kind1(
    ctx: Ctx,
    prefix: &str,
    height: u64,
    index: u32,
    anchor_height: u64,
) -> (ReceiptProof, Header) {
    let mut history = History::init(ctx.child("history"), prefix, Sequential)
        .await
        .unwrap();
    let mut target = Vec::new();
    for i in 0..anchor_height {
        let rs = block_receipts(i);
        let bytes = header(
            i,
            &receipts::root(&rs),
            &history.root().unwrap(),
            HEADER_PREFIX,
        );
        if i == height {
            target = bytes.clone();
        }
        let batch = history.stage(None, &block_digest(&bytes));
        history = history.apply(&batch).await.unwrap();
    }
    let anchor_bytes = header(
        anchor_height,
        &receipts::root(&[]),
        &history.root().unwrap(),
        HEADER_PREFIX,
    );
    let anchor = Header::decode(&anchor_bytes).unwrap();
    let rs = block_receipts(height);
    let mmr = history.proof(anchor_height, height).await.unwrap();
    let proof = ReceiptProof {
        receipt: rs[index as usize],
        index,
        branch: receipts::proof(&rs, index).unwrap(),
        header: target,
        anchor: Anchor::History {
            anchor_digest: anchor.digest,
            mmr_leaves: anchor_height,
            digests: mmr.digests,
        },
    };
    (proof, anchor)
}
