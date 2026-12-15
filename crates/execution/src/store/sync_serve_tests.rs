//! Y6: a live member serves a sync from its committed stores, read under its shared lock, and
//! keeps serving X's operations when it commits between two requests.

use super::{tests::*, *};
use crate::state::{
    FETCH_BATCH, Family, Op, Peer, scheme1,
    sync_fixtures::{TestState, big_block, chain_state},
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
        let member =
            TestStore::create_executed(ctx.child("member"), &layout("member"), blocks[0].clone())
                .await
                .unwrap();
        let member = extend(member, &blocks[1..=X as usize]).await;
        let shared = Arc::new(AsyncRwLock::new(Some(member)));

        // The offer is the published tip's, read with it.
        let (x, offer) = shared
            .read()
            .await
            .as_ref()
            .unwrap()
            .sync_offer()
            .await
            .unwrap();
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
        let state = TestState::sync(ctx.child("sync"), &layout("node"), &x.state_root, peer)
            .await
            .unwrap();
        assert_eq!(state.root(), offer.root);
        let commits = *source.commits.lock();
        // The last commit comes with the offer (D-8), so the replay is the only request here:
        // a commit came before it, and the reply is still X's.
        assert!(commits >= 1, "no commit before a request");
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

type SharedState = AsyncRwLock<Option<TestState>>;

/// A pruned state that applies one more block before serving each request.
struct PrunedCommitsBetween {
    shared: Arc<SharedState>,
    next: Mutex<u64>,
    commits: Mutex<usize>,
}

impl Source for PrunedCommitsBetween {
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = <SharedState as Source>::Error;

    async fn serve(&self, request: Request<Family>) -> source::Result<Self> {
        let n = {
            let mut next = self.next.lock();
            *next += 1;
            *next
        };
        {
            let mut slot = self.shared.write().await;
            let state = slot.take().unwrap();
            let batch = state.stage(None, &big_block(n, false)).await.unwrap();
            *slot = Some(state.apply(batch).await.unwrap());
        }
        *self.commits.lock() += 1;
        self.shared.serve(request).await
    }
}

/// Y6.2 with s > 0: a member whose state is pruned serves the boundary (one operation and the
/// pins at s) and the operations for X's offer, committing before each request.
#[test]
fn pruned_offer_syncs_while_the_member_commits() {
    run(|ctx| async move {
        let blocks = 70;
        let state = chain_state(&ctx, "member", blocks, false).await;
        let state = state.prune().await.unwrap();
        let offer = state.offer().await.unwrap();
        assert!(offer.range.start > 0, "nothing was pruned");
        let source = Arc::new(PrunedCommitsBetween {
            shared: Arc::new(AsyncRwLock::new(Some(state))),
            next: Mutex::new(blocks),
            commits: Mutex::new(0),
        });
        let peer = Peer {
            offer: offer.clone(),
            source: source.clone(),
        };
        let x_root = scheme1(&offer.root);
        let synced = TestState::sync(ctx.child("sync"), &layout("node"), &x_root, peer)
            .await
            .unwrap();
        assert_eq!(synced.root(), offer.root);
        let commits = *source.commits.lock();
        assert!(commits >= 3, "only {commits} commits between requests");
    });
}

/// Y6.2 with Q8: once a prune passes the operations a historical request names, the request is
/// refused, so the syncing node tries another peer; nothing panics.
#[test]
fn served_request_refused_after_state_prune() {
    run(|ctx| async move {
        let mut state = chain_state(&ctx, "member", 10, false).await;
        let offer = state.offer().await.unwrap();
        for n in 11..=70 {
            let batch = state.stage(None, &big_block(n, false)).await.unwrap();
            state = state.apply(batch).await.unwrap();
        }
        let state = state.prune().await.unwrap();
        assert!(
            state.retained().start > offer.range.start,
            "the prune passed X's start"
        );
        let request = Request::Operations {
            size: Location::new(offer.range.end),
            start: Location::new(offer.range.start),
            max_ops: NZU64!(FETCH_BATCH),
        };
        assert!(state.serve(request).await.is_err());
        let boundary = Request::Boundary {
            size: Location::new(offer.range.end),
            start: Location::new(offer.range.start),
        };
        assert!(state.serve(boundary).await.is_err());
    });
}

/// Y6.3: however many operations a peer asks for, one reply holds at most `FETCH_BATCH`.
#[test]
fn served_batches_are_capped() {
    run(|ctx| async move {
        let state = chain_state(&ctx, "member", 70, true).await;
        let offer = state.offer().await.unwrap();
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

/// Y6.2: a peer's state request is held only at a size some retained committed block's state
/// had, with a start below it and at or above the oldest operation kept. Every held request
/// serves; after a prune, a request below the archive's floor or the log's start is no longer
/// held, which is never an error (the prune needs the store exclusively, so it cannot come
/// between the check and the serve).
#[test]
fn state_requests_held_at_committed_sizes() {
    run(|ctx| async move {
        let blocks = build(&ctx, "held", &linear(LAST)).await;
        let store =
            TestStore::create_executed(ctx.child("member"), &layout("member"), blocks[0].clone())
                .await
                .unwrap();
        let store = extend(store, &blocks[1..=LAST as usize]).await;
        let request = |size: u64, start: u64| Request::Operations {
            size: Location::new(size),
            start: Location::new(start),
            max_ops: NZU64!(1),
        };
        let first = store.state.retained().start;
        let mut sizes = Vec::new();
        for h in 0..=LAST {
            let size = store.archive.size_at(h).await.unwrap().unwrap();
            assert!(store.holds_request(&request(size, first)).await.unwrap());
            assert!(
                store.serve(request(size, first)).await.is_ok(),
                "height {h}"
            );
            sizes.push(size);
        }
        assert_eq!(sizes.last(), Some(&store.state.retained().end));
        assert!(sizes.windows(2).all(|w| w[0] < w[1]));
        let tip = *sizes.last().unwrap();
        for (size, start) in [
            (tip - 1, first),
            (tip + 1, first),
            (sizes[3], sizes[3]),
            (sizes[3] + 1, first),
        ] {
            assert!(!store.holds_request(&request(size, start)).await.unwrap());
        }

        let (store, _) = store
            .prune_retained(LAST, Kept::for_tests(4))
            .await
            .unwrap();
        let floor = store.archive.floor().unwrap();
        assert!(floor > 3, "the prune passed height 3");
        let kept = store.state.retained().start;
        assert!(!store.holds_request(&request(sizes[3], kept)).await.unwrap());
        assert!(store.holds_request(&request(tip, kept)).await.unwrap());
        if kept > first {
            assert!(!store.holds_request(&request(tip, first)).await.unwrap());
        }
        assert!(store.serve(request(tip, kept)).await.is_ok());
    });
}
