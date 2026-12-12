//! Y6: a live member serves a sync from its committed stores, read under its shared lock, and
//! keeps serving X's operations when it commits between two requests.

use super::{tests::*, *};
use crate::state::{
    FETCH_BATCH, Family, Op, Peer, scheme1,
    sync_fixtures::{TestState, chain_state},
};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::Supervisor as _;
use commonware_storage::{
    merkle::Location,
    qmdb::sync::{Request, Response, Source, source},
};
use commonware_utils::{
    NZU64,
    sync::{AsyncRwLock, Mutex},
};
use std::{collections::VecDeque, sync::Arc};

/// The member's tip X, and the last block it commits.
const X: u64 = 10;
const LAST: u64 = 20;

type SharedStore = AsyncRwLock<Option<TestStore>>;

/// A member that commits its next block before serving each request.
struct CommitsBetween {
    shared: Arc<SharedStore>,
    blocks: Mutex<VecDeque<Block>>,
    commits: Mutex<usize>,
}

impl Source for CommitsBetween {
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = <SharedStore as Source>::Error;

    async fn serve(&self, request: Request<Family>) -> source::Result<Self> {
        let next = self.blocks.lock().pop_front();
        if let Some(block) = next {
            let mut slot = self.shared.write().await;
            let store = slot.take().unwrap();
            *slot = Some(extend(store, &[block]).await);
            *self.commits.lock() += 1;
        }
        self.shared.serve(request).await
    }
}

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

        // The member commits a block before each request it serves for X.
        let source = Arc::new(CommitsBetween {
            shared: shared.clone(),
            blocks: Mutex::new(
                blocks[X as usize + 1..=LAST as usize]
                    .iter()
                    .cloned()
                    .collect(),
            ),
            commits: Mutex::new(0),
        });
        let peer = Peer {
            offer: offer.clone(),
            source: source.clone(),
        };
        let (state, dropped) =
            TestState::sync(ctx.child("sync"), &layout("node"), &x.state_root, [peer])
                .await
                .unwrap();
        assert!(dropped.is_empty(), "{dropped:?}");
        assert_eq!(state.root(), offer.root);
        let commits = *source.commits.lock();
        assert!(commits >= 2, "only {commits} commits between requests");
        let tip = shared
            .read()
            .await
            .as_ref()
            .unwrap()
            .published()
            .tip()
            .header;
        assert_eq!(tip, header(&blocks[X as usize + commits]));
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
