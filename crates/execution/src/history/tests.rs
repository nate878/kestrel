//! Tests for storage spec M1–M4 (the parts that need no certification gate).

use super::*;
use commonware_cryptography::Hasher as _;
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use serde_json::{Value as Json, json};

type Ctx = deterministic::Context;
type Hist = History<Ctx, Sequential>;

const VECTOR: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/vectors/history-root.json");
const VECTOR_SIZES: [u64; 6] = [0, 1, 2, 3, 7, 64];

/// The block digest of height `i` in these tests.
fn block(i: u64) -> Digest {
    Sha256::hash(&[b"block".as_slice(), &i.to_be_bytes()])
}

fn hex(d: &Digest) -> String {
    d.0.iter().map(|b| format!("{b:02x}")).collect()
}

async fn open(ctx: &Ctx, label: &'static str, max_leaves: Option<u64>) -> Hist {
    open_at(ctx, label, "node", max_leaves).await
}

async fn open_at(ctx: &Ctx, label: &'static str, prefix: &str, max_leaves: Option<u64>) -> Hist {
    History::init(ctx.child(label), prefix, Sequential, max_leaves)
        .await
        .unwrap()
}

/// Appends blocks `from..to`, one applied batch each, as G2 does.
async fn append(mut hist: Hist, from: u64, to: u64) -> Hist {
    for i in from..to {
        let batch = hist.stage(None, &block(i));
        hist = hist.apply(&batch).await.unwrap();
    }
    hist
}

fn verifies(proof: &Proof, height: u64, root: &Digest) -> bool {
    proof.verify_element_inclusion(&hasher(), Location::new(height), &block(height), root)
}

fn run<F, Fut>(f: F) -> Fut::Output
where
    F: FnOnce(Ctx) -> Fut,
    Fut: Future,
{
    deterministic::Runner::default().start(f)
}

// ---- M1: the root ----

async fn roots_at(ctx: &Ctx, sizes: &[u64]) -> Vec<Digest> {
    let mut hist = open(ctx, "vector", None).await;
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
        let empty = open_at(&ctx, "empty", "empty", None).await;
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
        let mut hist = append(open(&ctx, "a", None).await, 0, 5).await;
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
        let hist = open(&ctx, "b", None).await;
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
        let hist = append(open(&ctx, "a", None).await, 0, LEAVES).await;
        let root = hist.root().unwrap();
        let hist = hist.prune(KEEP).await.unwrap();
        assert_eq!(hist.root().unwrap(), root);
        for height in KEEP..LEAVES {
            let proof = hist.proof(LEAVES, height).await.unwrap();
            assert!(verifies(&proof, height, &root), "leaf {height}");
        }
        // The first blob is gone.
        assert!(matches!(
            hist.proof(LEAVES, 100).await,
            Err(Error::Merkle {
                source: MerkleError::ElementPruned(_),
                ..
            })
        ));
        drop(hist);
        let hist = append(open(&ctx, "b", None).await, LEAVES, LEAVES + 1).await;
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
        let hist = append(open(&ctx, "a", None).await, 0, 40).await;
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

/// `init` with `max_leaves` discards a suffix durably (used by G4).
#[test]
fn history_init_at_most_discards_suffix() {
    run(|ctx| async move {
        let hist = append(open(&ctx, "a", None).await, 0, 10).await;
        let root_at_8 = {
            let small = append(open_at(&ctx, "other", "other", None).await, 0, 8).await;
            small.root().unwrap()
        };
        drop(hist);
        let hist = open(&ctx, "b", Some(8)).await;
        assert_eq!((hist.leaves(), hist.root().unwrap()), (8, root_at_8));
        drop(hist);
        let hist = open(&ctx, "c", None).await;
        assert_eq!(hist.leaves(), 8);
    });
}
