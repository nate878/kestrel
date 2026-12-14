//! The store's verification gate: one slot, the newest view first, nothing at or below the
//! finalized view.

use super::*;
use futures::FutureExt as _;

#[test]
fn newest_view_goes_first() {
    futures::executor::block_on(async {
        let gate = Gate::default();
        let held = gate.acquire(1).await.unwrap();
        let mut views: Vec<_> = [3, 9, 5]
            .into_iter()
            .map(|v| (v, Box::pin(gate.acquire(v))))
            .collect();
        for (_, w) in &mut views {
            assert!(w.as_mut().now_or_never().is_none());
        }
        let mut order = Vec::new();
        drop(held);
        while !views.is_empty() {
            let i = views
                .iter_mut()
                .position(|(_, w)| w.as_mut().now_or_never().is_some_and(|p| p.is_some()))
                .unwrap();
            order.push(views.remove(i).0);
        }
        assert_eq!(order, vec![9, 5, 3]);
    });
}

#[test]
fn finalized_views_never_run() {
    futures::executor::block_on(async {
        let gate = Gate::default();
        let held = gate.acquire(10).await.unwrap();
        let mut stale = Box::pin(gate.acquire(4));
        let mut live = Box::pin(gate.acquire(6));
        assert!(stale.as_mut().now_or_never().is_none());
        assert!(live.as_mut().now_or_never().is_none());
        gate.finalized(5);
        // The waiter at view 4 is released without the slot; a new one is refused at once.
        assert!(matches!(stale.as_mut().now_or_never(), Some(None)));
        assert!(matches!(gate.acquire(5).now_or_never(), Some(None)));
        drop(held);
        assert!(live.as_mut().now_or_never().unwrap().is_some());
    });
}

#[test]
fn cancelled_waiter_releases_the_slot() {
    futures::executor::block_on(async {
        let gate = Gate::default();
        let held = gate.acquire(1).await.unwrap();
        // Handed the slot, then dropped before it is polled again: the slot moves on.
        let mut first = Box::pin(gate.acquire(8));
        let mut second = Box::pin(gate.acquire(7));
        assert!(first.as_mut().now_or_never().is_none());
        assert!(second.as_mut().now_or_never().is_none());
        drop(held);
        drop(first);
        let permit = second.as_mut().now_or_never().unwrap();
        assert!(permit.is_some());
        assert!(
            gate.acquire(1).now_or_never().is_none(),
            "the second waiter holds it"
        );
    });
}

#[test]
fn cancelled_waiters_leave_no_entry() {
    futures::executor::block_on(async {
        let gate = Gate::default();
        let held = gate.acquire(1).await.unwrap();
        for view in 2..100 {
            let mut w = Box::pin(gate.acquire(view));
            assert!(w.as_mut().now_or_never().is_none());
        }
        assert_eq!(gate.waiting(), 0);
        drop(held);
        assert!(gate.acquire(5).now_or_never().unwrap().is_some());
    });
}
