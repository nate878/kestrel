//! Codec limits round-trip through the WAL; oversized blocks and too many speculative blocks
//! are refused; a wrong applied MMR root halts (M2).

use super::{tests::*, *};
use crate::{
    receipts::Receipt,
    state::{Changes, VALUE_MAX},
};
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

fn value(n: usize, seed: u64) -> Vec<u8> {
    let d = h("value", seed);
    (0..n).map(|i| d[i % 32]).collect()
}

fn receipts(n: usize) -> Vec<Receipt> {
    (0..n as u64)
        .map(|i| core::array::from_fn(|j| h("receipt-limit", i)[j % 32]))
        .collect()
}

/// `n` new accounts of `len`-byte values, keyed from `base`.
fn accounts(base: u64, n: usize, len: usize) -> Changes {
    (0..n as u64)
        .map(|i| (key(base + i), Some(value(len, base + i))))
        .collect()
}

async fn created(ctx: &Ctx, blocks: &[Block]) -> TestStore {
    TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap()
}

/// Blocks at every per-block codec limit are certified, written, replayed after a crash and
/// committed.
#[test]
fn wal_entries_round_trip_at_codec_limits() {
    let specs = || {
        vec![
            Spec::seeded(0, 0),
            Spec {
                parent: 0,
                changes: accounts(10_000, MAX_CHANGES, 1),
                receipts: receipts(MAX_RECEIPTS),
                header_len: HEADER_MAX,
            },
            Spec {
                parent: 1,
                changes: accounts(20_000, 1, VALUE_MAX),
                receipts: Vec::new(),
                header_len: HEADER_PREFIX,
            },
        ]
    };
    let (_, checkpoint) =
        deterministic::Runner::default().start_and_recover(move |ctx| async move {
            let blocks = build_custom(&ctx, "ref", specs()).await;
            assert!(blocks[1].entry_bytes() <= MAX_ENTRY_BYTES);
            let store = created(&ctx, &blocks).await;
            drop(certify_all(store, &blocks[1..3]).await);
        });
    deterministic::Runner::from(checkpoint).start(move |ctx| async move {
        let blocks = build_custom(&ctx, "ref2", specs()).await;
        let finalized = BTreeMap::from([(1, digest(&blocks[1])), (2, digest(&blocks[2]))]);
        let (store, unresolved) = TestStore::open(ctx.child("open"), &layout("node"), &finalized)
            .await
            .unwrap();
        assert!(unresolved.is_empty());
        assert_eq!(store.published().tip().header, header(&blocks[2]));
    });
}

/// A block over any per-block bound is refused before it is executed.
#[test]
fn oversized_blocks_refused() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let mut store = created(&ctx, &blocks).await;
        let with = |changes: Option<Changes>, receipts: Option<Vec<Receipt>>| {
            let mut b = blocks[1].clone();
            if let Some(c) = changes {
                b.changes = c;
            }
            if let Some(r) = receipts {
                b.receipts = r;
            }
            b
        };
        let big = accounts(30_000, MAX_ENTRY_BYTES / VALUE_MAX + 1, VALUE_MAX);
        let cases = [
            (
                with(Some(accounts(10_000, MAX_CHANGES + 1, 1)), None),
                "changes",
            ),
            (with(None, Some(receipts(MAX_RECEIPTS + 1))), "receipts"),
            (with(Some(big), None), "bytes"),
        ];
        for (block, what) in cases {
            let (s, verdict) = store.certify(block).await.unwrap();
            store = s;
            let ok = matches!(
                (what, verdict),
                ("changes", Err(Reject::TooManyChanges(_)))
                    | ("receipts", Err(Reject::TooManyReceipts(_)))
                    | ("bytes", Err(Reject::TooLarge(_)))
            );
            assert!(ok, "{what}");
        }
        drop(certify(store, &blocks[1]).await);
    });
}

/// At most `MAX_PENDING_BLOCKS` certified, unfinalized blocks; finalizing frees room.
#[test]
fn speculative_blocks_capped() {
    run(|ctx| async move {
        let n = MAX_PENDING_BLOCKS as u64 + 1;
        let blocks = build(&ctx, "ref", &linear(n)).await;
        let store = created(&ctx, &blocks).await;
        let store = certify_all(store, &blocks[1..=MAX_PENDING_BLOCKS]).await;
        let (store, verdict) = store.certify(blocks[n as usize].clone()).await.unwrap();
        assert!(matches!(verdict, Err(Reject::TooManyPending)));
        let store = finalize(store, &blocks[1]).await;
        drop(certify(store, &blocks[n as usize]).await);
    });
}

/// At most `MAX_PENDING_BYTES` of certified, unfinalized entries.
#[test]
fn speculative_bytes_capped() {
    run(|ctx| async move {
        // Each block just under `MAX_ENTRY_BYTES`.
        let per_block = (MAX_ENTRY_BYTES - 64 * 1_024) / (VALUE_MAX + 40);
        let fits = MAX_PENDING_BYTES / MAX_ENTRY_BYTES + 1;
        let mut specs = vec![Spec::seeded(0, 0)];
        for i in 1..=fits + 1 {
            specs.push(Spec {
                parent: i - 1,
                changes: accounts(100_000 * i as u64, per_block, VALUE_MAX),
                receipts: Vec::new(),
                header_len: HEADER_PREFIX,
            });
        }
        let blocks = build_custom(&ctx, "ref", specs).await;
        let size = blocks[1].entry_bytes();
        assert!(size <= MAX_ENTRY_BYTES);
        let room = MAX_PENDING_BYTES / size;
        assert!(room < MAX_PENDING_BLOCKS && room < blocks.len() - 1);
        let store = created(&ctx, &blocks).await;
        let store = certify_all(store, &blocks[1..=room]).await;
        let (store, verdict) = store.certify(blocks[room + 1].clone()).await.unwrap();
        assert!(matches!(verdict, Err(Reject::TooManyPending)));
        let store = finalize(store, &blocks[1]).await;
        drop(certify(store, &blocks[room + 1]).await);
    });
}

#[test]
fn wrong_applied_history_root_halts() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let store = created(&ctx, &blocks).await;
        let mut store = certify(store, &blocks[1]).await;
        let reader = store.published();
        store.hooks.wrong_history_root = true;
        assert!(matches!(
            store.finalize(digest(&blocks[1])).await,
            Err(Error::Corrupt(_))
        ));
        assert_eq!(reader.tip().header.height, 0);
    });
}
