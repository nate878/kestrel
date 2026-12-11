//! Tests for storage spec G1–G3, Q4 and M2, and the fixtures `crash_tests` shares.

use super::*;
use crate::{
    history::batch_root,
    receipts::{self, Receipt},
    state::{Changes, Key, Layout, scheme1},
};
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;

pub(super) type Ctx = deterministic::Context;
pub(super) type TestStore = Store<Ctx, EightCap, Sequential>;

pub(super) fn layout(prefix: &str) -> Layout<EightCap, Sequential> {
    Layout {
        prefix: prefix.into(),
        translator: EightCap,
        strategy: Sequential,
    }
}

pub(super) fn h(label: &str, i: u64) -> [u8; 32] {
    Sha256::hash(&[label.as_bytes(), &i.to_be_bytes()]).0
}

pub(super) fn key(i: u64) -> Key {
    Key::new(h("account", i))
}

/// Seed `s`'s changes: two balance updates, a new account and, for linear seeds from 3 on, a
/// delete of the account seed s − 3 added. Fork seeds (≥ 1,000) delete nothing.
pub(super) fn changes(s: u64) -> Changes {
    let mut c = Changes::new();
    c.insert(key(s % 4), Some(h("balance", 1_000 + s).to_vec()));
    c.insert(key((s + 1) % 4), Some(h("balance", 2_000 + s).to_vec()));
    c.insert(key(100 + s), Some(h("balance", 3_000 + s).to_vec()));
    if (3..1_000).contains(&s) {
        c.insert(key(100 + s - 3), None);
    }
    c
}

fn block_receipts(s: u64) -> Vec<Receipt> {
    (0..s % 5)
        .map(|j| {
            let seed = h("receipt", s * 16 + j);
            core::array::from_fn(|k| seed[k % 32])
        })
        .collect()
}

/// A HeaderV1 prefix with the given roots, padded with zeros to `len` bytes; the other fields
/// are fixed per height.
pub(super) fn header_bytes(
    height: u64,
    parent: &Digest,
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
    b.extend_from_slice(&h("tx", height));
    b.extend_from_slice(&receipts_root.0);
    b.extend_from_slice(&state_root.0);
    b.extend_from_slice(&history_root.0);
    b.extend_from_slice(&[0; 32]);
    assert_eq!(b.len(), HEADER_PREFIX);
    b.resize(len, 0);
    b
}

/// One block for [`build_custom`]: its parent's index, contents and header length.
pub(super) struct Spec {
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
pub(super) async fn build(ctx: &Ctx, label: &'static str, specs: &[(usize, u64)]) -> Vec<Block> {
    let specs = specs.iter().map(|&(p, s)| Spec::seeded(p, s)).collect();
    build_custom(ctx, label, specs).await
}

/// As [`build`], with any contents; `specs[0]` is genesis (its parent is ignored).
pub(super) async fn build_custom(ctx: &Ctx, label: &'static str, specs: Vec<Spec>) -> Vec<Block> {
    let l = layout(label);
    let mut specs = specs.into_iter();
    let genesis_spec = specs.next().unwrap();
    let state = State::create(ctx.child("ref_state"), &l, &genesis_spec.changes)
        .await
        .unwrap();
    let history = History::init(ctx.child("ref_history"), label, Sequential, None)
        .await
        .unwrap();
    let genesis = Block {
        header: header_bytes(
            0,
            &Digest::from([0; 32]),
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
        let header = header_bytes(
            heights[p] + 1,
            &block_digest(&blocks[p].header),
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
pub(super) fn linear(n: u64) -> Vec<(usize, u64)> {
    (0..=n).map(|i| (i.saturating_sub(1) as usize, i)).collect()
}

pub(super) fn digest(b: &Block) -> Digest {
    block_digest(&b.header)
}

pub(super) fn header(b: &Block) -> Header {
    Header::decode(&b.header).unwrap()
}

pub(super) async fn certify(store: TestStore, b: &Block) -> TestStore {
    let (store, verdict) = store.certify(b.clone()).await.unwrap();
    assert_eq!(verdict.unwrap(), digest(b));
    store
}

pub(super) async fn certify_all(mut store: TestStore, blocks: &[Block]) -> TestStore {
    for b in blocks {
        store = certify(store, b).await;
    }
    store
}

pub(super) async fn finalize(store: TestStore, b: &Block) -> TestStore {
    let (store, verdict) = store.finalize(digest(b)).await.unwrap();
    assert!(verdict.is_ok());
    store
}

/// Delivers a finalized block (G5) and expects it committed.
pub(super) async fn deliver(store: TestStore, b: &Block) -> TestStore {
    let (store, verdict) = store.deliver(b.clone()).await.unwrap();
    assert!(verdict.is_ok());
    assert_eq!(store.published().tip().header, header(b));
    store
}

/// Certifies and finalizes `blocks` in order.
pub(super) async fn extend(mut store: TestStore, blocks: &[Block]) -> TestStore {
    for b in blocks {
        store = certify(store, b).await;
        store = finalize(store, b).await;
    }
    store
}

pub(super) fn tip_height(store: &TestStore) -> u64 {
    store.published().tip().header.height
}

pub(super) fn run<F, Fut>(f: F) -> Fut::Output
where
    F: FnOnce(Ctx) -> Fut,
    Fut: Future,
{
    deterministic::Runner::default().start(f)
}

/// `block` with header bytes `at..at + 32` replaced.
fn tamper(block: &Block, at: usize) -> Block {
    let mut b = block.clone();
    b.header[at] ^= 1;
    b
}

// ---- G1: the certification gate ----

/// Certification fails on any bad root, value or parent, and writes nothing; it succeeds only
/// once the WAL sync succeeds.
#[test]
fn certify_rejects_and_writes_nothing() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(3)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let mut bad_value = blocks[1].clone();
        bad_value.changes.insert(key(7), Some(Vec::new()));
        let mut too_short = blocks[1].clone();
        too_short.header.truncate(HEADER_PREFIX - 1);
        let cases = [
            (tamper(&blocks[1], 153), "state root"),
            (tamper(&blocks[1], 121), "receipts root"),
            (tamper(&blocks[1], 185), "history root"),
            (tamper(&blocks[1], 57), "parent"),
            (bad_value, "value"),
            (too_short, "header"),
            (blocks[2].clone(), "parent not certified"),
        ];
        let mut store = store;
        for (block, what) in cases {
            let (s, verdict) = store.certify(block.clone()).await.unwrap();
            store = s;
            let ok = matches!(
                (what, verdict),
                ("state root", Err(Reject::StateRoot))
                    | ("receipts root", Err(Reject::ReceiptsRoot))
                    | ("history root", Err(Reject::HistoryRoot))
                    | (
                        "parent" | "parent not certified",
                        Err(Reject::UnknownParent)
                    )
                    | ("value", Err(Reject::Changes(_)))
                    | ("header", Err(Reject::HeaderLength(_)))
            );
            assert!(ok, "{what}");
            // Nothing was recorded: finalizing it is refused.
            let (s, verdict) = store.finalize(digest(&block)).await.unwrap();
            store = s;
            assert!(matches!(verdict, Err(Reject::NotCertified)), "{what}");
            assert_eq!(tip_height(&store), 0, "{what}");
        }
        // Rejections changed nothing: the good block still certifies.
        let store = extend(store, &blocks[1..2]).await;
        assert_eq!(tip_height(&store), 1);
    });
}

/// A failing WAL sync fails certification (G1 step 3).
#[test]
fn certify_waits_for_execution_and_wal_sync() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        ctx.storage_fault_config().write().sync_rate = Some(commonware_utils::probability!(1.0));
        assert!(matches!(
            store.certify(blocks[1].clone()).await,
            Err(Error::Wal { .. })
        ));
    });
}

// ---- G2: finalized application in parent order ----

#[test]
fn apply_in_parent_order() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let mut store = certify_all(store, &blocks[1..]).await;
        for (i, expected) in [(3, 0), (5, 0), (2, 0), (4, 0), (1, 5)] {
            store = finalize(store, &blocks[i]).await;
            assert_eq!(tip_height(&store), expected, "after finalizing {i}");
        }
        assert_eq!(
            scheme1(&store.state().root()),
            header(&blocks[5]).state_root
        );
        assert_eq!(store.history().leaves(), 6);
    });
}

/// Finalizing a descendant applies nothing until its ancestors are finalized; finalizing a
/// sibling drops the other branch's batches (Q3).
#[test]
fn never_apply_descendant_batch() {
    run(|ctx| async move {
        // 1: genesis ← 1a ← 2a, genesis ← 1b ← 2b.
        let specs = [(0, 0), (0, 1), (1, 2), (0, 1_001), (3, 1_002)];
        let blocks = build(&ctx, "ref", &specs).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let genesis_root = store.state().root();
        let store = certify_all(store, &blocks[1..]).await;
        let store = finalize(store, &blocks[2]).await;
        assert_eq!(store.state().root(), genesis_root);
        assert_eq!(store.history().leaves(), 1);
        assert_eq!(tip_height(&store), 0);

        let store = finalize(store, &blocks[3]).await;
        assert_eq!(tip_height(&store), 1);
        assert_eq!(store.published().tip().header, header(&blocks[3]));
        // 1a and 2a are stale: dropped, and 2a can no longer be committed.
        let (store, verdict) = store.finalize(digest(&blocks[1])).await.unwrap();
        assert!(matches!(verdict, Err(Reject::NotCertified)));
        let (_, verdict) = store.certify(blocks[2].clone()).await.unwrap();
        assert!(matches!(verdict, Err(Reject::UnknownParent)));
    });
}

/// During G2's steps readers stay on the published view of h − 1 (G2, G3).
#[test]
fn readers_stay_on_published_view() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let points = [
            (Point::BeforeBoundary, "a"),
            (Point::AfterBoundary, "b"),
            (Point::AfterHistory, "c"),
            (Point::AfterState, "d"),
        ];
        for (point, prefix) in points {
            let store = TestStore::create(ctx.child(prefix), &layout(prefix), blocks[0].clone())
                .await
                .unwrap();
            let mut store = certify(store, &blocks[1]).await;
            let reader = store.published();
            store.hooks.stop = Some(point);
            assert!(matches!(
                store.finalize(digest(&blocks[1])).await,
                Err(Error::Stopped(p)) if p == point
            ));
            assert_eq!(reader.tip().header, header(&blocks[0]), "{point:?}");
        }
    });
}

/// The tip moves only after both stores commit, then to the committed block, and never back.
#[test]
fn tip_published_after_commit() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let reader = store.published();
        assert_eq!(reader.tip().header, header(&blocks[0]));
        let mut store = certify(store, &blocks[1]).await;
        store.hooks.stop = Some(Point::AfterPublish);
        assert!(store.finalize(digest(&blocks[1])).await.is_err());
        assert_eq!(reader.tip().header, header(&blocks[1]));

        let store = TestStore::create(ctx.child("create2"), &layout("two"), blocks[0].clone())
            .await
            .unwrap();
        let store = extend(store, &blocks[1..]).await;
        let reader = store.published();
        let (store, _) = store.finalize(digest(&blocks[1])).await.unwrap();
        let (store, _) = store.finalize(digest(&blocks[0])).await.unwrap();
        let (store, _) = store.finalize(digest(&blocks[2])).await.unwrap();
        assert_eq!(reader.tip().header, header(&blocks[2]));
        drop(store);
    });
}

// ---- Q4: applied state matches its header ----

#[test]
fn applied_root_matches_header() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(8)).await;
        let mut store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        assert_eq!(
            scheme1(&store.state().root()),
            header(&blocks[0]).state_root
        );
        for b in &blocks[1..] {
            store = extend(store, std::slice::from_ref(b)).await;
            assert_eq!(scheme1(&store.state().root()), header(b).state_root);
        }
    });
}

#[test]
fn root_mismatch_halts() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let mut store = certify(store, &blocks[1]).await;
        let reader = store.published();
        store.hooks.wrong_root = true;
        assert!(matches!(
            store.finalize(digest(&blocks[1])).await,
            Err(Error::Corrupt(_))
        ));
        assert_eq!(reader.tip().header.height, 0);
    });
}

// ---- M2: history checks before and after the append ----

/// A block whose `history_root` disagrees with the staged MMR is refused, and nothing is staged.
#[test]
fn history_checked_before_append() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        let store = certify(store, &blocks[1]).await;
        // Block 2 claiming the history of a chain without block 1.
        let mut wrong = blocks[2].clone();
        wrong.header[185..217].copy_from_slice(&header(&blocks[1]).history_root.0);
        let (store, verdict) = store.certify(wrong).await.unwrap();
        assert!(matches!(verdict, Err(Reject::HistoryRoot)));
        let store = certify(store, &blocks[2]).await;
        let store = finalize(store, &blocks[2]).await;
        let store = finalize(store, &blocks[1]).await;
        assert_eq!(tip_height(&store), 2);
    });
}

/// After block h commits, the MMR holds h + 1 leaves with the root block h + 1's header carries.
#[test]
fn history_count_and_root_after_append() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let mut store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        for h in 0..6 {
            assert_eq!(store.history().leaves(), h as u64 + 1);
            assert_eq!(
                store.history().root().unwrap(),
                header(&blocks[h + 1]).history_root
            );
            store = extend(store, &blocks[h + 1..h + 2]).await;
        }
    });
}

/// After block h commits, the WAL keeps only blocks h − 1 and up: what G4 needs.
#[test]
fn wal_keeps_only_what_restart_needs() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(5)).await;
        let store = TestStore::create(ctx.child("create"), &layout("node"), blocks[0].clone())
            .await
            .unwrap();
        assert_eq!(store.wal.oldest(), Some(0));
        let store = extend(store, &blocks[1..6]).await;
        assert_eq!(store.wal.oldest(), Some(4));
        drop(store);
        let (store, _) = TestStore::open(ctx.child("open"), &layout("node"), &BTreeMap::new())
            .await
            .unwrap();
        assert_eq!(tip_height(&store), 5);
    });
}
