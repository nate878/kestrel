//! Storage spec, Measurements S4 reports (M-3): the kind-1 receipt proof for the oldest block of
//! RT1's 7 days at the 250 ms target, built from a history MMR of the chain's length and
//! verified by the wallet.

use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, tokio};
use kestrel_execution::history::History;
use kestrel_execution::store::MAX_RECEIPTS;
use kestrel_protocol::header::{Header, block_digest};
use kestrel_protocol::receipts::{self, Receipt};
use kestrel_wallet::proof::{Anchor, ReceiptProof};

use super::{Fields, TempDir, header};

/// Blocks in 7 days at 4 per second.
const SEVEN_DAYS: u64 = 7 * 86_400 * 4;

/// Leaves appended per synced batch while building: CW walks a batch's ancestors on each
/// merkleize, so a chunk stays short.
const CHUNK: u64 = 64;

/// A full block's receipts: `MAX_RECEIPTS`, so the BMT branch is as long as G1 allows.
fn full_receipts(height: u64) -> Vec<Receipt> {
    (0..MAX_RECEIPTS as u64)
        .map(|j| {
            let seed = Sha256::hash(&[
                b"receipt".as_slice(),
                &height.to_be_bytes(),
                &j.to_be_bytes(),
            ])
            .0;
            core::array::from_fn(|k| if k == 0 { 0x01 } else { seed[k % 32] })
        })
        .collect()
}

/// The encoded proof of the receipt with the longest branch in the full block at `height`,
/// against the anchor at height `leaves`, and its MMR digests, after the wallet verified it.
async fn kind1(ctx: &tokio::Context, leaves: u64, height: u64) -> (usize, usize) {
    let receipts = full_receipts(height);
    // The receipt with the longest BMT branch: CW omits a sibling a node is paired with itself,
    // so the last receipt of an odd-sized level has a shorter branch.
    let branch = |i: u32| {
        receipts::proof(&receipts, i)
            .expect("BMT proof")
            .siblings
            .len()
    };
    let index = (0..receipts.len() as u32)
        .max_by_key(|&i| (branch(i), core::cmp::Reverse(i)))
        .expect("receipts");
    let proved = header(&Fields {
        height,
        receipts_root: receipts::root(&receipts).0,
        ..Fields::default()
    });
    let mut history = History::init(ctx.child("history"), "history", Sequential)
        .await
        .expect("open the history");
    let mut next = 0;
    while next < leaves {
        let end = (next + CHUNK).min(leaves);
        // CW holds a batch's ancestors weakly, so the chunk's batches are kept until applied.
        let mut chain = Vec::new();
        for i in next..end {
            let digest = if i == height {
                block_digest(&proved)
            } else {
                Sha256::hash(&[b"block".as_slice(), &i.to_be_bytes()])
            };
            chain.push(history.stage(chain.last(), &digest));
        }
        history = history
            .apply(chain.last().expect("a nonempty chunk"))
            .await
            .expect("apply");
        next = end;
    }
    assert_eq!(history.leaves(), leaves);
    let anchor = header(&Fields {
        height: leaves,
        history_root: history.root().expect("the history root").0,
        ..Fields::default()
    });
    let anchor = Header::decode(&anchor).expect("a HeaderV1");
    let digests = history.proof(leaves, height).await.expect("proof").digests;
    let count = digests.len();
    let bytes = ReceiptProof {
        receipt: receipts[index as usize],
        index,
        branch: receipts::proof(&receipts, index).expect("BMT proof"),
        header: proved,
        anchor: Anchor::History {
            anchor_digest: anchor.digest,
            mmr_leaves: leaves,
            digests,
        },
    }
    .encode()
    .expect("encode");
    let verified = ReceiptProof::decode(&bytes)
        .expect("decode")
        .verify(&anchor, height, index)
        .expect("the wallet verifies it");
    assert_eq!(verified.height, height);
    (bytes.len(), count)
}

/// M-3: the chain exactly 7 days old (and a day older), and an anchor of 2²² − 1 blocks, the
/// most MMR peaks below 2²², each proving the oldest block of a 7-day window.
#[test]
#[ignore = "S4 measurement; run by hand (storage spec, Measurements S4 reports)"]
fn measure_kind1_receipt_proof() {
    println!("| Anchor height | Proved height | MMR digests | Proof bytes |");
    println!("| --- | --- | --- | --- |");
    for leaves in [SEVEN_DAYS + 1, SEVEN_DAYS + 86_400 * 4, (1 << 22) - 1] {
        let height = leaves - SEVEN_DAYS;
        let dir = TempDir::new("kind1");
        let (bytes, digests) = dir
            .runner()
            .start(|ctx| async move { kind1(&ctx, leaves, height).await });
        println!("| {leaves} | {height} | {digests} | {bytes} |");
    }
}
