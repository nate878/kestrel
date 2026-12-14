//! BP2's order: tip per byte, highest first, then arrival, with each sender's nonces in turn.

use super::fixtures::{fresh, tx, wallet};
use super::order::Order;
use kestrel_protocol::tx::Transaction;

fn order(pool: &[Transaction]) -> Vec<usize> {
    Order::new(pool)
        .map(|t| pool.iter().position(|p| std::ptr::eq(p, t)).unwrap())
        .collect()
}

/// Tip per byte decides across senders, ties go to the earlier arrival, and the comparison
/// does not overflow at the largest tips.
#[test]
fn order_by_tip_per_byte() {
    let (a, b, c, d) = (wallet(1), wallet(2), wallet(3), wallet(4));
    // 10 / 2,662, 20 / 4,040 (a first send) and 10 / 2,662 again: b's ratio is the highest
    // (20 × 2,662 > 10 × 4,040), then a and c by arrival.
    let pool = vec![
        tx(&a, 0, fresh(9), 1, 10, false),
        tx(&b, 0, fresh(9), 1, 20, true),
        tx(&c, 0, fresh(9), 1, 10, false),
    ];
    assert_eq!(order(&pool), [1, 0, 2]);

    let pool = vec![
        tx(&a, 0, fresh(9), 1, u64::MAX - 1, true),
        tx(&d, 0, fresh(9), 1, u64::MAX, false),
        tx(&c, 0, fresh(9), 1, u64::MAX, false),
    ];
    assert_eq!(order(&pool), [1, 2, 0]);
}

/// A sender's later nonce never comes before its earlier one, however high its tip; two
/// transactions with one nonce come in arrival order, and each is offered once.
#[test]
fn order_keeps_nonces_consecutive() {
    let (a, b) = (wallet(1), wallet(2));
    let pool = vec![
        tx(&a, 1, fresh(9), 1, 1_000_000, false),
        tx(&b, 0, fresh(9), 1, 5, false),
        tx(&a, 0, fresh(9), 1, 1, false),
        tx(&a, 1, fresh(9), 2, 1_000_000, false),
    ];
    // b's head (5) beats a's head (nonce 0, tip 1); then a's nonce 0, then its two nonce-1
    // transactions in arrival order.
    assert_eq!(order(&pool), [1, 2, 0, 3]);
    assert!(Order::new(&[]).next().is_none());
}
