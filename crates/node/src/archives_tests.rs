use super::*;
use crate::start::tests::finalization;
use commonware_runtime::{Runner as _, deterministic};
use commonware_utils::sync::Mutex;
use core::time::Duration;
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};

type Ctx = deterministic::Context;

fn view(f: Option<Finalized>) -> Option<u64> {
    f.map(|f| f.round().view().get())
}

/// AP6 (decision 0047): marshal starts from its newest finalization at or below the committed
/// height, or the synced one if newer; Simplex from marshal's newest, or the synced one if newer.
/// Only a node with neither starts from genesis, so a node whose genesis is pruned never needs
/// it once it holds a finalization.
#[test]
fn marshal_starts_from_its_floor_once_it_holds_a_finalization() {
    deterministic::Runner::default().start(|ctx: Ctx| async move {
        let page_cache = CacheRef::new(commonware_utils::NZU16!(1024), NZUsize!(10));
        let mut archive: Archive<Ctx, Finalized> = open(
            &ctx,
            ("finalizations", "finalizations"),
            &page_cache,
            kestrel_consensus::committee::MAX_ADMITTED,
        )
        .await
        .unwrap();
        assert_eq!(
            view(newest_at_or_below(&archive, u64::MAX).await.unwrap()),
            None
        );
        let (marshal, simplex) = starts(None, None, None);
        assert_eq!((view(marshal), view(simplex)), (None, None));

        // Heights 3, 5 and 9, each finalized at the view of its height.
        for h in [3, 5, 9] {
            archive = archive
                .put_sync(h, Digest::from([h as u8; 32]), &finalization(h))
                .await
                .unwrap();
        }
        let below = |h| newest_at_or_below(&archive, h);
        assert_eq!(view(below(2).await.unwrap()), None);
        assert_eq!(view(below(7).await.unwrap()), Some(5));
        assert_eq!(view(below(9).await.unwrap()), Some(9));
        assert_eq!(view(below(u64::MAX).await.unwrap()), Some(9));

        // Marshal's floor lies at or below committed − 4, its durable processed height at least
        // (G5), so CW leaves it as it is; only with none there does it take one up to committed.
        let at = |committed| floor_height(&archive, committed, 4);
        assert_eq!(view(at(9).await.unwrap()), Some(5));
        assert_eq!(view(at(8).await.unwrap()), Some(3));
        assert_eq!(view(at(6).await.unwrap()), Some(5));
        assert_eq!(view(at(2).await.unwrap()), None);

        // Committed at 7: marshal from 5, Simplex from 9; a newer synced entry wins for both.
        let (marshal, simplex) = starts(
            below(7).await.unwrap(),
            below(u64::MAX).await.unwrap(),
            None,
        );
        assert_eq!((view(marshal), view(simplex)), (Some(5), Some(9)));
        let (marshal, simplex) = starts(
            below(7).await.unwrap(),
            below(u64::MAX).await.unwrap(),
            Some(finalization(6)),
        );
        assert_eq!((view(marshal), view(simplex)), (Some(6), Some(9)));
        // A synced node (b … X) before marshal archived anything starts from X.
        let (marshal, simplex) = starts(None, None, Some(finalization(12)));
        assert_eq!((view(marshal), view(simplex)), (Some(12), Some(12)));
    });
}

/// B4 on the store's schedule: every `PRUNE_EVERY`, marshal is asked to prune below
/// committed − `RT0_HEIGHTS`, and never for b = 0.
#[test]
fn marshal_pruned_on_the_store_schedule() {
    deterministic::Runner::default().start(|ctx: Ctx| async move {
        let committed = Arc::new(AtomicU64::new(100));
        let asked = Arc::new(Mutex::new(Vec::new()));
        let _task = ctx.child("prune").spawn({
            let (committed, asked) = (committed.clone(), asked.clone());
            move |ctx| {
                prune_marshal(
                    ctx,
                    move || committed.load(Ordering::Relaxed),
                    move |b: Height| asked.lock().push(b.get()),
                )
            }
        });
        let second = Duration::from_secs(1);
        ctx.sleep(PRUNE_EVERY + second).await;
        assert!(asked.lock().is_empty(), "b = 0 is never asked");
        committed.store(RT0_HEIGHTS + 100, Ordering::Relaxed);
        ctx.sleep(PRUNE_EVERY - second * 3).await;
        assert!(asked.lock().is_empty(), "nothing between periods");
        ctx.sleep(second * 4).await;
        assert_eq!(*asked.lock(), vec![100]);
        committed.store(RT0_HEIGHTS + 8_000, Ordering::Relaxed);
        ctx.sleep(PRUNE_EVERY).await;
        assert_eq!(*asked.lock(), vec![100, 8_000]);
    });
}
