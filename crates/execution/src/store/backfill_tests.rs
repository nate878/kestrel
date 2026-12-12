//! Tests for storage spec Y3: header and receipt backfill.

use super::{testing::*, *};
use crate::receipts::Receipt;

fn retained(b: &Block) -> Retained {
    Retained {
        header: b.header.clone(),
        receipts: b.receipts.clone(),
    }
}

/// Blocks `from` down to `to`, newest first.
fn down(blocks: &[Block], from: u64, to: u64) -> Vec<Retained> {
    (to..=from)
        .rev()
        .map(|i| retained(&blocks[i as usize]))
        .collect()
}

/// Y3: responses newest first, from X down to b, each hanging from the one before; then the
/// backfill is complete and nothing below b is taken.
#[test]
fn backfill_accepts_chain_down_to_floor() {
    run(|ctx| async move {
        let blocks = build(&ctx, "chain", &linear(20)).await;
        let x = header(&blocks[20]);
        let mut backfill = Backfill::new(&x, 5);
        assert_eq!(backfill.next(), Some(20));
        let mut heights = Vec::new();
        for (from, to) in [(20, 17), (16, 9), (8, 5)] {
            let accepted = backfill.accept(down(&blocks, from, to)).unwrap();
            for (header, block) in &accepted {
                assert_eq!(block, &retained(&blocks[header.height as usize]));
            }
            heights.extend(accepted.iter().map(|(h, _)| h.height));
            assert_eq!(backfill.next(), to.checked_sub(1).filter(|&n| n >= 5));
        }
        assert_eq!(heights, (5..=20).rev().collect::<Vec<_>>());
        // A response that runs past b after a valid prefix is refused whole.
        let mut crossing = Backfill::new(&x, 5);
        crossing.accept(down(&blocks, 20, 7)).unwrap();
        assert_eq!(
            crossing.accept(down(&blocks, 6, 3)),
            Err(BackfillReject::BelowFloor { height: 4 })
        );
        assert_eq!(crossing.next(), Some(6));
        assert_eq!(
            backfill.accept(down(&blocks, 4, 4)),
            Err(BackfillReject::BelowFloor { height: 4 })
        );
        // A response must hold 1 to 256 blocks.
        let mut fresh = Backfill::new(&x, 0);
        assert_eq!(fresh.accept(vec![]), Err(BackfillReject::Count(0)));
        let many = vec![retained(&blocks[20]); BACKFILL_BATCH + 1];
        assert_eq!(
            fresh.accept(many),
            Err(BackfillReject::Count(BACKFILL_BATCH + 1))
        );
        // Genesis down to itself.
        let mut genesis = Backfill::new(&header(&blocks[0]), 0);
        assert_eq!(genesis.accept(down(&blocks, 0, 0)).unwrap().len(), 1);
        assert_eq!(genesis.next(), None);
    });
}

/// Y3: a block that does not hash to the parent its successor names (a changed header, a
/// skipped height, another X) or does not decode is refused with nothing of its response taken;
/// the honest response is then accepted.
#[test]
fn backfill_rejects_broken_parent_chain() {
    run(|ctx| async move {
        let blocks = build(&ctx, "chain", &linear(12)).await;
        let x = header(&blocks[12]);
        let mut backfill = Backfill::new(&x, 0);
        backfill.accept(down(&blocks, 12, 10)).unwrap();

        let mut changed = down(&blocks, 9, 6);
        changed[2].header[160] ^= 1;
        assert_eq!(
            backfill.accept(changed),
            Err(BackfillReject::Chain { height: 7 })
        );
        let mut skipped = down(&blocks, 9, 6);
        skipped.remove(1);
        assert_eq!(
            backfill.accept(skipped),
            Err(BackfillReject::Chain { height: 8 })
        );
        let mut short = down(&blocks, 9, 6);
        short[3].header.truncate(10);
        assert!(matches!(
            backfill.accept(short),
            Err(BackfillReject::Header(why)) if why.contains("HeaderLength(10)")
        ));
        assert_eq!(backfill.next(), Some(9));
        backfill.accept(down(&blocks, 9, 0)).unwrap();
        assert_eq!(backfill.next(), None);

        // Another chain's block at X's height is not X.
        let other = build(&ctx, "other", &[(0, 0), (0, 77)]).await;
        let mut from_x = Backfill::new(&header(&blocks[1]), 0);
        assert_eq!(
            from_x.accept(down(&other, 1, 1)),
            Err(BackfillReject::Chain { height: 1 })
        );
    });
}

/// Y3, R1: receipts whose BMT root is not the header's `receipts_root`, or more than a block
/// can hold, are refused.
#[test]
fn backfill_rejects_receipts_root_mismatch() {
    run(|ctx| async move {
        let blocks = build(&ctx, "chain", &linear(6)).await;
        let x = header(&blocks[6]);
        let mut backfill = Backfill::new(&x, 0);
        let mut dropped = down(&blocks, 6, 3);
        assert!(!dropped[2].receipts.is_empty());
        dropped[2].receipts.pop();
        assert_eq!(
            backfill.accept(dropped),
            Err(BackfillReject::ReceiptsRoot { height: 4 })
        );
        let mut many = down(&blocks, 6, 6);
        let receipt: Receipt = many[0].receipts[0];
        many[0].receipts = vec![receipt; MAX_RECEIPTS + 1];
        assert_eq!(
            backfill.accept(many),
            Err(BackfillReject::TooManyReceipts {
                height: 6,
                count: MAX_RECEIPTS + 1
            })
        );
        assert_eq!(backfill.next(), Some(6));
        backfill.accept(down(&blocks, 6, 0)).unwrap();
    });
}

/// Y3: a header must be at the height its place in the chain gives, even when its successor
/// names its digest.
#[test]
fn backfill_rejects_wrong_height() {
    run(|ctx| async move {
        let blocks = build(&ctx, "chain", &linear(3)).await;
        let bytes = |height: u64, parent: &Digest, b: &Block| {
            let h = header(b);
            let roots = (&h.receipts_root, &h.state_root, &h.history_root);
            header_bytes(height, parent, roots, HEADER_PREFIX)
        };
        // A header claiming height 7, named as the parent of a block at height 3.
        let liar = bytes(7, &header(&blocks[2]).parent, &blocks[2]);
        let child = bytes(3, &block_digest(&liar), &blocks[3]);
        let mut backfill = Backfill::new(&Header::decode(&child).unwrap(), 0);
        let response = vec![
            Retained {
                header: child,
                receipts: blocks[3].receipts.clone(),
            },
            Retained {
                header: liar,
                receipts: blocks[2].receipts.clone(),
            },
        ];
        assert_eq!(
            backfill.accept(response),
            Err(BackfillReject::Height {
                expected: 2,
                got: 7
            })
        );
        assert_eq!(backfill.next(), Some(3));
    });
}
