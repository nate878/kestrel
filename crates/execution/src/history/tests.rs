//! Tests for storage spec M1–M4 (the parts that need no certification gate).

use super::*;
use commonware_cryptography::Hasher as _;
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Storage as _, Supervisor as _, deterministic};
use commonware_storage::merkle::Position;
use serde_json::{Value as Json, json};

pub(super) type Ctx = deterministic::Context;
pub(super) type Hist = History<Ctx, Sequential>;

const VECTOR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/history-root.json");
const VECTOR_SIZES: [u64; 6] = [0, 1, 2, 3, 7, 64];

/// The block digest of height `i` in these tests.
pub(super) fn block(i: u64) -> Digest {
    Sha256::hash(&[b"block".as_slice(), &i.to_be_bytes()])
}

fn hex(d: &Digest) -> String {
    d.0.iter().map(|b| format!("{b:02x}")).collect()
}

async fn open(ctx: &Ctx, label: &'static str) -> Hist {
    open_at(ctx, label, "node").await
}

pub(super) async fn open_at(ctx: &Ctx, label: &'static str, prefix: &str) -> Hist {
    History::init(ctx.child(label), prefix, Sequential)
        .await
        .unwrap()
}

/// Appends blocks `from..to`, one applied batch each, as G2 does.
pub(super) async fn append(mut hist: Hist, from: u64, to: u64) -> Hist {
    for i in from..to {
        let batch = hist.stage(None, &block(i));
        hist = hist.apply(&batch).await.unwrap();
    }
    hist
}

pub(super) fn verifies(proof: &Proof, height: u64, root: &Digest) -> bool {
    proof.verify_element_inclusion(&hasher(), Location::new(height), &block(height), root)
}

pub(super) fn run<F, Fut>(f: F) -> Fut::Output
where
    F: FnOnce(Ctx) -> Fut,
    Fut: Future,
{
    deterministic::Runner::default().start(f)
}

// ---- M1: the root ----

async fn roots_at(ctx: &Ctx, sizes: &[u64]) -> Vec<Digest> {
    let mut hist = open(ctx, "vector").await;
    let mut roots = Vec::new();
    for &n in sizes {
        let from = hist.leaves();
        hist = append(hist, from, n).await;
        roots.push(hist.root().unwrap());
    }
    roots
}

fn history_vector(roots: &[Digest]) -> Json {
    json!({
        "description": "History MMR roots (storage spec M1): Standard<Sha256> with ForwardFold \
            bagging, inactive_peaks 0, leaf i = SHA-256(\"block\" || i as u64 BE). The header at \
            height h carries the root over h leaves.",
        "roots": VECTOR_SIZES.iter().zip(roots).map(|(n, r)| json!({
            "leaves": n,
            "root": hex(r),
        })).collect::<Vec<_>>(),
    })
}

#[test]
fn history_root_vector() {
    run(|ctx| async move {
        let roots = roots_at(&ctx, &VECTOR_SIZES).await;
        let stored: Json = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
        assert_eq!(stored, history_vector(&roots));
        // Genesis carries the root of no leaves.
        let empty = open_at(&ctx, "empty", "empty").await;
        assert_eq!(empty.root().unwrap(), roots[0]);
    });
}

#[test]
#[ignore = "regenerates vectors/history-root.json; run only with a spec change"]
fn regenerate_vectors() {
    let roots = run(|ctx| async move { roots_at(&ctx, &VECTOR_SIZES).await });
    std::fs::write(
        VECTOR,
        serde_json::to_string_pretty(&history_vector(&roots)).unwrap() + "\n",
    )
    .unwrap();
}

// ---- M2: staged leaves equal applied ones ----

/// A chain of staged, unapplied leaves has the roots the MMR has once each is applied in order,
/// and survives a restart.
#[test]
fn history_speculative_equals_applied() {
    run(|ctx| async move {
        let mut hist = append(open(&ctx, "a").await, 0, 5).await;
        let mut staged: Vec<Batch<Sequential>> = Vec::new();
        for i in 5..9 {
            let batch = hist.stage(staged.last(), &block(i));
            staged.push(batch);
        }
        let expected: Vec<_> = staged.iter().map(|b| batch_root(b).unwrap()).collect();
        assert_eq!(expected[0].0, 6);
        assert_eq!(expected[3].0, 9);
        for (batch, (leaves, root)) in staged.iter().zip(&expected) {
            hist = hist.apply(batch).await.unwrap();
            assert_eq!((hist.leaves(), hist.root().unwrap()), (*leaves, *root));
        }
        drop(hist);
        let hist = open(&ctx, "b").await;
        assert_eq!((hist.leaves(), hist.root().unwrap()), expected[3]);
    });
}

// ---- M3: pruning keeps the root ----

/// Pruning removes whole 4,096-node blobs, so the chain spans three of them.
#[test]
fn history_prune_keeps_root_and_proofs() {
    const LEAVES: u64 = 5_000;
    const KEEP: u64 = 4_500;
    run(|ctx| async move {
        let hist = append(open(&ctx, "a").await, 0, LEAVES).await;
        let root = hist.root().unwrap();
        let blobs = ctx.scan("node-history-nodes-blobs").await.unwrap();
        assert!(blobs.len() >= 3, "{} blobs", blobs.len());
        let hist = hist.prune(KEEP).await.unwrap();
        let blobs = ctx.scan("node-history-nodes-blobs").await.unwrap();
        assert!(
            !blobs.contains(&0u64.to_be_bytes().to_vec()),
            "the first blob is kept"
        );
        assert_eq!(hist.root().unwrap(), root);
        for height in KEEP..LEAVES {
            let proof = hist.proof(LEAVES, height).await.unwrap();
            assert!(verifies(&proof, height, &root), "leaf {height}");
        }
        // The first blob is gone: the leaf is unavailable, which is not corruption.
        assert!(matches!(
            hist.proof(LEAVES, 100).await,
            Err(Error::Unavailable {
                leaves: LEAVES,
                height: 100
            })
        ));
        drop(hist);
        let hist = append(open(&ctx, "b").await, LEAVES, LEAVES + 1).await;
        let proof = hist.proof(LEAVES, KEEP).await.unwrap();
        assert!(verifies(&proof, KEEP, &root));
    });
}

// ---- M4: proofs at the anchor's size ----

/// A kind-1 proof built at an anchor's size verifies against that anchor's `history_root`
/// after the MMR has grown, and not against a later root.
#[test]
fn history_proof_at_anchor_size() {
    run(|ctx| async move {
        let hist = append(open(&ctx, "a").await, 0, 40).await;
        let anchor_root = hist.root().unwrap();
        let hist = append(hist, 40, 64).await;
        let later_root = hist.root().unwrap();
        let proof = hist.proof(40, 10).await.unwrap();
        assert_eq!(*proof.leaves, 40);
        assert!(verifies(&proof, 10, &anchor_root));
        assert!(!verifies(&proof, 10, &later_root));
        assert!(!proof.verify_element_inclusion(
            &hasher(),
            Location::new(10),
            &block(11),
            &anchor_root
        ));
        // Not past the MMR's size, nor a leaf outside the anchor's.
        assert!(hist.proof(65, 10).await.is_err());
        assert!(hist.proof(40, 40).await.is_err());
    });
}

/// P4 (owner, after PR 2 round 2): a request outside the retained window is checked before
/// anything is built and answered unavailable: a size past the MMR's, a leaf at or past the
/// requested size, a pruned leaf. A retained leaf at any anchor size either proves against that
/// size's root or is unavailable; it never surfaces Commonware's `ElementPruned` or
/// `RangeOutOfBounds`.
#[test]
fn history_proof_unavailable_outside_window() {
    const LEAVES: u64 = 64;
    run(|ctx| async move {
        let sizes: Vec<u64> = (1..=LEAVES).collect();
        let roots = roots_at(&ctx, &sizes).await;
        let hist = append(open_at(&ctx, "a", "pruned").await, 0, LEAVES).await;
        let hist = hist.prune(40).await.unwrap();
        let oldest = hist.oldest();
        assert!((1..=40).contains(&oldest), "oldest {oldest}");
        let unavailable = |leaves, height| Error::Unavailable { leaves, height };
        for (leaves, height) in [
            (LEAVES + 1, 50),
            (u64::MAX, 50),
            (LEAVES, LEAVES),
            (50, 51),
            (LEAVES, oldest - 1),
            (LEAVES, 0),
        ] {
            let got = hist.proof(leaves, height).await.unwrap_err();
            assert_eq!(got.to_string(), unavailable(leaves, height).to_string());
        }
        for leaves in oldest + 1..=LEAVES {
            for height in [oldest, leaves - 1] {
                match hist.proof(leaves, height).await {
                    Ok(proof) => assert!(
                        verifies(&proof, height, &roots[leaves as usize - 1]),
                        "leaf {height} at {leaves}"
                    ),
                    Err(Error::Unavailable { .. }) => {}
                    Err(e) => unreachable!("leaf {height} at {leaves}: {e}"),
                }
            }
        }
        assert!(hist.proof(LEAVES, LEAVES - 1).await.is_ok());
    });
    // A leaf CW reports pruned or out of range while building is unavailable too; any other CW
    // error is kept.
    let at = |source| proof_error(source, 9, 3).to_string();
    let unavailable = Error::Unavailable {
        leaves: 9,
        height: 3,
    }
    .to_string();
    assert_eq!(
        at(MerkleError::ElementPruned(Position::new(4))),
        unavailable
    );
    assert_eq!(
        at(MerkleError::RangeOutOfBounds(Location::new(9))),
        unavailable
    );
    assert!(matches!(
        proof_error(MerkleError::MissingNode(Position::new(4)), 9, 3),
        Error::Merkle { .. }
    ));
}

/// Reopening keeps every complete leaf: G4 relies on seeing a leaf past the boundary.
#[test]
fn history_init_keeps_every_complete_leaf() {
    run(|ctx| async move {
        let hist = append(open(&ctx, "a").await, 0, 10).await;
        let root = hist.root().unwrap();
        drop(hist);
        let hist = open(&ctx, "b").await;
        assert_eq!((hist.leaves(), hist.root().unwrap()), (10, root));
    });
}
