//! M1 PR 10: what decision 0042's two ways to cut a block's certification cost could save,
//! measured before any code for either. It times one member's certification of a full block
//! (`writer::run_case`), then the same number of signature checks alone: one after another, as
//! execution makes them, and split over 2, 4 and 8 threads.
//! - **A cache of verified transactions** saves, for each transaction this member's admission
//!   already checked, that check: at most the whole "signatures" row.
//! - **Checking a block's signatures in parallel** saves the difference between the rows.
//!
//! Run by hand as `writer.rs` says, `certify_signature_share` in place of `writer_work`.

use std::hint::black_box;
use std::time::{Duration, Instant};

use kestrel_crypto::composite::{
    CompositePublicKey, CompositePurpose, CompositeSigningKey, SIGNATURE_LEN,
};
use kestrel_crypto::context::{ChainId, CompositeContext, CompositeRole};

use super::writer;

/// Rounds of signature checks timed; the median is reported (`run_case`'s certify time is a mean
/// over its blocks).
const ROUNDS: usize = 9;
/// The bytes a transfer's signature covers, near enough: checking hashes them once.
const MESSAGE: usize = 200;

type Signed = (CompositePublicKey, Vec<u8>, [u8; SIGNATURE_LEN]);

fn signed(chain: &ChainId, n: usize) -> Vec<Signed> {
    (0..n)
        .map(|i| {
            let mut seed = [0x5a; 64];
            seed[..8].copy_from_slice(&(i as u64).to_be_bytes());
            let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending)
                .expect("an account seed");
            let mut message = vec![0x11; MESSAGE];
            message[..8].copy_from_slice(&(i as u64).to_be_bytes());
            let context = CompositeContext::new(CompositeRole::Tx, chain);
            let signature = key.sign(&context, &message).expect("a signature");
            (key.public_key(), message, signature)
        })
        .collect()
}

fn check(chain: &ChainId, txs: &[Signed]) {
    let context = CompositeContext::new(CompositeRole::Tx, chain);
    for (key, message, signature) in txs {
        // As `authorize` does: the key is decoded from its stored bytes each time.
        let key = CompositePublicKey::from_bytes(key.as_bytes()).expect("a public key");
        assert!(black_box(key.verify(&context, message, signature)).is_ok());
    }
}

fn median(mut round: impl FnMut()) -> Duration {
    let mut times: Vec<Duration> = (0..ROUNDS)
        .map(|_| {
            let start = Instant::now();
            round();
            start.elapsed()
        })
        .collect();
    times.sort();
    times[ROUNDS / 2]
}

#[test]
#[ignore = "a measurement: run by hand, optimized as `writer.rs` says (decision 0042)"]
fn certify_signature_share() {
    let full = writer::run_case(false);
    let chain = ChainId([7; 32]);
    let txs = signed(&chain, full.txs);
    let ms = |d: Duration| d.as_secs_f64() * 1e3;
    println!("{} transfers a block", full.txs);
    println!("| step | ms |\n| --- | ---: |");
    println!("| certify the block | {:.1} |", ms(full.certify));
    let alone = median(|| check(&chain, &txs));
    println!("| its signatures, one thread | {:.1} |", ms(alone));
    for threads in [2, 4, 8] {
        let split = median(|| {
            std::thread::scope(|scope| {
                for part in txs.chunks(txs.len().div_ceil(threads)) {
                    let chain = &chain;
                    scope.spawn(move || check(chain, part));
                }
            });
        });
        println!("| its signatures, {threads} threads | {:.1} |", ms(split));
    }
}
