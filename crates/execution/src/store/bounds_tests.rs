//! Codec limits round-trip through the WAL; oversized blocks are refused; a wrong applied MMR
//! root halts (M2).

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

/// Blocks at every per-block codec limit are committed and written to the WAL, then read back
/// and re-applied after a crash past the boundary record.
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
            let mut store = deliver(store, &blocks[1]).await;
            store.hooks.stop = Some(Point::AfterBoundary);
            assert!(matches!(
                store.deliver_executed(blocks[2].clone()).await,
                Err(Error::Stopped(Point::AfterBoundary))
            ));
        });
    deterministic::Runner::from(checkpoint).start(move |ctx| async move {
        let blocks = build_custom(&ctx, "ref2", specs()).await;
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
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
            let (s, verdict) = store.certify_executed(block, Vec::new()).await.unwrap();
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

#[test]
fn wrong_applied_history_root_halts() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(1)).await;
        let store = created(&ctx, &blocks).await;
        let mut store = certify(store, &blocks[1]).await;
        let reader = store.published();
        store.hooks.wrong_history_root = true;
        assert!(matches!(
            store.deliver_executed(blocks[1].clone()).await,
            Err(Error::Corrupt(_))
        ));
        assert_eq!(reader.tip().header.height, 0);
    });
}

/// A WAL frame over `MAX_ENTRY_BYTES` is corrupt at replay, though every field is within its
/// own bound: no commit writes one.
#[test]
fn oversized_wal_frame_is_corrupt() {
    run(|ctx| async move {
        let small = vec![
            Spec::seeded(0, 0),
            Spec {
                parent: 0,
                changes: accounts(10_000, 1, 1),
                receipts: Vec::new(),
                header_len: HEADER_PREFIX,
            },
        ];
        let blocks = build_custom(&ctx, "frame", small).await;
        drop(created(&ctx, &blocks).await);
        let mut block = blocks[1].clone();
        block.changes = accounts(30_000, MAX_ENTRY_BYTES / VALUE_MAX + 1, VALUE_MAX);
        assert!(block.changes.len() <= MAX_CHANGES && block.entry_bytes() > MAX_ENTRY_BYTES);
        let wal = Wal::init(ctx.child("wal"), "node", u64::MAX)
            .await
            .unwrap()
            .0;
        drop(wal.append_raw(1, 0, block, Vec::new()).await.unwrap());
        let opened = TestStore::open(ctx.child("open"), &layout("node")).await;
        assert!(
            matches!(&opened, Err(Error::Corrupt(m)) if m.contains("MAX_ENTRY_BYTES")),
            "{:?}",
            opened.err()
        );
    });
}
