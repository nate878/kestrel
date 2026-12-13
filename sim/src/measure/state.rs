//! Storage spec, Measurements S4 reports: state proof sizes in both record shapes (M-1), and the
//! proof and sampling helpers the other measurements share.

use commonware_cryptography::{Hasher as _, Sha256};
use commonware_runtime::Runner as _;
use kestrel_execution::state::{Key, Record, record_key};
use kestrel_protocol::state::scheme1;
use kestrel_wallet::proof::{Body, StateProof};

use super::{MeasuredState, Shape, TempDir, absent, account, build};

/// Accounts, and absent keys, proved in each state.
pub(super) const SAMPLES: u64 = 1_000;

/// The `s`-th of `n` accounts sampled.
pub(super) fn sample(n: u64, s: u64) -> u64 {
    let digest = Sha256::hash(&[b"sample".as_slice(), &s.to_be_bytes()]);
    u64::from_be_bytes(digest.0[..8].try_into().expect("eight bytes")) % n
}

/// The wallet's encoding of a proof that `account`'s balance leaf holds a value (or none),
/// after the wallet verified it against the state root.
pub(super) async fn proof(state: &MeasuredState, account: &Key, present: bool) -> Vec<u8> {
    let qmdb_root = state.root();
    let key = &record_key(Record::Balance, account);
    let body = if present {
        let (proof, value) = state.prove_present(key).await.expect("prove present");
        Body::Present { value, proof }
    } else {
        Body::Absent(state.prove_absent(key).await.expect("prove absent"))
    };
    let bytes = StateProof {
        account: account.clone(),
        qmdb_root,
        body,
    }
    .encode()
    .expect("encode");
    let value = StateProof::decode(&bytes)
        .expect("decode")
        .verify(&scheme1(&qmdb_root), account)
        .expect("the wallet verifies it");
    assert_eq!(value.is_some(), present);
    bytes
}

/// The smallest, median and largest of `values`.
pub(super) fn spread<T: Copy + Ord>(mut values: Vec<T>) -> (T, T, T) {
    values.sort_unstable();
    (
        values[0],
        values[values.len() / 2],
        values[values.len() - 1],
    )
}

/// One state's proof sizes: present (the balance leaf) and absent, smallest, median, largest.
async fn sizes(state: &MeasuredState, accounts: u64) -> [(usize, usize, usize); 2] {
    let mut present = Vec::new();
    let mut missing = Vec::new();
    for s in 0..SAMPLES {
        present.push(
            proof(state, &account(sample(accounts, s)), true)
                .await
                .len(),
        );
        missing.push(proof(state, &absent(s), false).await.len());
    }
    [spread(present), spread(missing)]
}

fn measure_sizes(accounts: &[u64]) {
    println!("| Accounts | Shape | Present (min, median, max) | Absent (min, median, max) |");
    println!("| --- | --- | --- | --- |");
    for &n in accounts {
        for shape in [Shape::Apart, Shape::InLeaf] {
            let dir = TempDir::new("sizes");
            let [p, a] = dir.runner().start(|ctx| async move {
                let state = build(&ctx, "sizes", shape, n).await;
                sizes(&state, n).await
            });
            println!(
                "| {n} | {} | {}, {}, {} | {}, {}, {} |",
                shape.name(),
                p.0,
                p.1,
                p.2,
                a.0,
                a.1,
                a.2
            );
        }
    }
}

/// M-1 at 10⁴ and 10⁶ accounts (10⁷ is not measured: owner, 2026-12-12).
#[test]
#[ignore = "S4 measurement; run by hand (storage spec, Measurements S4 reports)"]
fn measure_state_proof_sizes() {
    measure_sizes(&[10_000, 1_000_000]);
}
