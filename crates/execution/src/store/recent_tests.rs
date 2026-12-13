//! V2 (execution spec; plan D-5): a transaction's `recent` names an ancestor of its block,
//! genesis included, less than 600,000 ms older, found in this call's executed blocks, the
//! cache or the retained-block archive.

use super::real_tests::{bytes, child, child_at, created, genesis, genesis_block, transfer};
use super::testing::{TestStore, layout};
use super::{Error, Reject};
use crate::ledger::validity::{BlockReject, Chain, RECENT_MS};
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};

/// An ancestor 599,999 ms older is in the window and one 600,000 ms older is not: the block is
/// refused by the transaction's index and nothing is held; finalized, it stops the node.
#[test]
fn recent_window() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let t = genesis.header.timestamp_ms;
        let txs = || vec![transfer(&chain, genesis.digest(), 0)];
        let inside = child_at(
            &store,
            &chain,
            &g,
            (&genesis.header, t + RECENT_MS - 1),
            1,
            txs(),
        );
        let inside = inside.await;
        let outside = child_at(
            &store,
            &chain,
            &g,
            (&genesis.header, t + RECENT_MS),
            1,
            txs(),
        );
        let outside = outside.await;

        let (store, verdict) = store.certify(&chain, &bytes(&outside), &[]).await.unwrap();
        assert!(
            matches!(
                verdict,
                Err(Reject::Invalid(BlockReject::Recent { index: 0 }))
            ),
            "{verdict:?}"
        );
        assert!(store.pending.is_empty());
        let (store, verdict) = store.certify(&chain, &bytes(&inside), &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), inside.digest());
        let stopped = store.deliver(&chain, &bytes(&outside)).await;
        assert!(matches!(stopped, Err(Error::Corrupt(_))));
    });
}

/// A sibling's digest is refused, and so is any digest off the block's ancestry. An ancestor
/// is found wherever it is held: executed in the same call from ancestry, cached, or committed.
#[test]
fn recent_must_be_ancestor() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let gd = genesis.digest();
        let b1 = child(
            &store,
            &chain,
            &g,
            &genesis.header,
            1,
            vec![transfer(&chain, gd, 0)],
        );
        let b1 = b1.await;
        let (store, verdict) = store.certify(&chain, &bytes(&b1), &[]).await.unwrap();
        assert!(verdict.is_ok());
        let s1 = child(
            &store,
            &chain,
            &g,
            &genesis.header,
            2,
            vec![transfer(&chain, gd, 0)],
        );
        let s1 = s1.await;
        let (store, verdict) = store.certify(&chain, &bytes(&s1), &[]).await.unwrap();
        assert!(verdict.is_ok());

        // Cached: the parent is an ancestor, the sibling is not.
        let bad = child(
            &store,
            &chain,
            &g,
            &b1.header,
            3,
            vec![transfer(&chain, s1.digest(), 1)],
        );
        let bad = bad.await;
        let (store, verdict) = store.certify(&chain, &bytes(&bad), &[]).await.unwrap();
        assert!(matches!(
            verdict,
            Err(Reject::Invalid(BlockReject::Recent { index: 0 }))
        ));
        let b2 = child(
            &store,
            &chain,
            &g,
            &b1.header,
            3,
            vec![transfer(&chain, b1.digest(), 1)],
        );
        let b2 = b2.await;
        let (store, verdict) = store.certify(&chain, &bytes(&b2), &[]).await.unwrap();
        assert!(verdict.is_ok());
        let b3 = child(
            &store,
            &chain,
            &g,
            &b2.header,
            4,
            vec![transfer(&chain, b1.digest(), 2)],
        );
        let b3 = b3.await;

        // Executed in the same call: after a restart, b3 certifies from its ancestry.
        drop(store);
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        let ancestry = [bytes(&b1), bytes(&b2)];
        let (store, verdict) = store.certify(&chain, &bytes(&b3), &ancestry).await.unwrap();
        assert_eq!(verdict.unwrap(), b3.digest());

        // Committed: b1 and b2 are in the archive, and genesis below them.
        let (store, verdict) = store.deliver(&chain, &bytes(&b1)).await.unwrap();
        assert!(verdict.is_ok());
        let (store, verdict) = store.deliver(&chain, &bytes(&b2)).await.unwrap();
        assert!(verdict.is_ok());
        let txs = vec![transfer(&chain, gd, 3), transfer(&chain, s1.digest(), 4)];
        let b4 = child(&store, &chain, &g, &b3.header, 5, txs).await;
        let (store, verdict) = store.certify(&chain, &bytes(&b4), &[]).await.unwrap();
        assert!(matches!(
            verdict,
            Err(Reject::Invalid(BlockReject::Recent { index: 1 }))
        ));
        let txs = vec![transfer(&chain, gd, 3), transfer(&chain, b2.digest(), 4)];
        let b4 = child(&store, &chain, &g, &b3.header, 5, txs).await;
        let (_, verdict) = store.certify(&chain, &bytes(&b4), &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), b4.digest());
    });
}
