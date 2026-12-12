//! Y6: a live member serves a sync from its committed stores, read under its shared lock, and
//! keeps serving X's operations after it commits past X.

use super::{tests::*, *};
use crate::state::{
    FETCH_BATCH, Peer, scheme1,
    sync_fixtures::{TestState, chain_state},
};
use commonware_runtime::{Spawner as _, Supervisor as _};
use commonware_storage::{
    merkle::Location,
    qmdb::sync::{Request, Response, Source as _},
};
use commonware_utils::{NZU64, sync::AsyncRwLock};
use std::sync::Arc;

/// The member's tip X, and the last block it commits.
const X: u64 = 10;
const LAST: u64 = 20;

#[test]
fn served_offer_syncs_while_the_member_commits() {
    run(|ctx| async move {
        let blocks = build(&ctx, "served", &linear(LAST)).await;
        let member = TestStore::create(ctx.child("member"), &layout("member"), blocks[0].clone())
            .await
            .unwrap();
        let member = extend(member, &blocks[1..=X as usize]).await;
        let shared = Arc::new(AsyncRwLock::new(Some(member)));

        // The offer is the published tip's, read with it.
        let (x, offer) = shared.read().await.as_ref().unwrap().sync_offer();
        assert_eq!(x, header(&blocks[X as usize]));
        assert_eq!(scheme1(&offer.root), x.state_root);

        // The member commits past X before the sync, and goes on committing during it.
        let commit = |shared: Arc<AsyncRwLock<Option<TestStore>>>, blocks: Vec<Block>| async move {
            for block in blocks {
                let mut slot = shared.write().await;
                let store = slot.take().unwrap();
                *slot = Some(extend(store, &[block]).await);
            }
        };
        commit(
            shared.clone(),
            blocks[X as usize + 1..X as usize + 5].to_vec(),
        )
        .await;
        let rest = blocks[X as usize + 5..=LAST as usize].to_vec();
        let committer = ctx.child("committer").spawn({
            let shared = shared.clone();
            move |_| commit(shared, rest)
        });

        let peer = Peer {
            offer: offer.clone(),
            source: shared.clone(),
        };
        let (state, dropped) =
            TestState::sync(ctx.child("sync"), &layout("node"), &x.state_root, [peer])
                .await
                .unwrap();
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(state.root(), offer.root);
        committer.await.unwrap();
        let tip = shared
            .read()
            .await
            .as_ref()
            .unwrap()
            .published()
            .tip()
            .header;
        assert_eq!(tip, header(&blocks[LAST as usize]));
    });
}

/// Y6.3: however many operations a peer asks for, one reply holds at most `FETCH_BATCH`.
#[test]
fn served_batches_are_capped() {
    run(|ctx| async move {
        let state = chain_state(&ctx, "member", 70, true).await;
        let offer = state.offer();
        assert!(offer.range.end - offer.range.start > 2 * FETCH_BATCH);
        let request = Request::Operations {
            size: Location::new(offer.range.end),
            start: Location::new(offer.range.start),
            max_ops: NZU64!(u64::MAX),
        };
        let (response, _) = state.serve(request).await.unwrap();
        let Response::Operations { operations, .. } = response else {
            unreachable!("an operations request");
        };
        assert_eq!(operations.len() as u64, FETCH_BATCH);
    });
}
