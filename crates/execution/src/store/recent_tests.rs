//! V2 (execution spec; plan D-5): a transaction's `recent` names an ancestor of its block,
//! genesis included, less than 600,000 ms older, found in this call's executed blocks, the
//! cache or the retained-block archive.

use super::real_tests::{bytes, child, child_at, created, genesis, genesis_block, transfer};
use super::testing::{TestStore, layout};
use super::{Block, Error, Kept, Reject};
use crate::ledger::execute::{View, execute};
use crate::ledger::validity::{self, BlockReject, Chain, RECENT_MS};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use kestrel_protocol::{block::Block as ProtocolBlock, header::HeaderM1};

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

/// An ancestor replayed from ancestry is held to V2 too: one whose `recent` names no ancestor,
/// cached here only through the executed-block form, is refused when a restart makes the
/// store execute it again, and nothing is held or written.
#[test]
fn replayed_ancestor_held_to_recent() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let b1 = child(
            &store,
            &chain,
            &g,
            &genesis.header,
            1,
            vec![transfer(&chain, genesis.digest(), 0)],
        )
        .await;
        let (store, verdict) = store.certify(&chain, &bytes(&b1), &[]).await.unwrap();
        assert!(verdict.is_ok());
        let nowhere = Digest::from([0x77; 32]);
        let b2 = child(
            &store,
            &chain,
            &g,
            &b1.header,
            2,
            vec![transfer(&chain, nowhere, 1)],
        )
        .await;
        let executed = executed_form(&store, &chain, &b2, &b1.header).await;
        let (store, verdict) = store.certify_executed(executed, Vec::new()).await.unwrap();
        assert!(verdict.is_ok());
        let b3 = child(
            &store,
            &chain,
            &g,
            &b2.header,
            3,
            vec![transfer(&chain, b1.digest(), 2)],
        )
        .await;
        drop(store);

        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        let wal = store.wal.newest();
        let ancestry = [bytes(&b1), bytes(&b2)];
        let (store, verdict) = store.certify(&chain, &bytes(&b3), &ancestry).await.unwrap();
        assert!(
            matches!(
                verdict,
                Err(Reject::Invalid(BlockReject::Recent { index: 0 }))
            ),
            "{verdict:?}"
        );
        assert!(store.pending.is_empty());
        assert_eq!(store.wal.newest(), wal);
    });
}

/// `block`'s executed form on `parent`, whose state `store` holds, without V2.
async fn executed_form(
    store: &TestStore,
    chain: &Chain,
    block: &ProtocolBlock,
    parent: &HeaderM1,
) -> Block {
    let payout = validity::check(chain, block, parent).unwrap();
    let view = View {
        state: &store.state,
        parent: store
            .pending
            .get(&(parent.height, parent.digest()))
            .map(|p| &p.state),
    };
    let executed = execute(
        &view,
        chain.params(),
        block.header.height,
        &block.txs,
        &payout,
    )
    .await
    .unwrap()
    .unwrap();
    Block {
        header: block.header.encode().to_vec(),
        changes: executed.changes,
        receipts: executed.receipts,
    }
}

/// After a prune, a block naming the oldest retained ancestor certifies and finalizes: the walk
/// stops at the match and never reads the pruned height below it. An empty block reads no
/// ancestor at all (Codex 2d2 round 2).
#[test]
fn walk_stops_at_the_oldest_retained() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let mut store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let mut headers = vec![genesis.header];
        for view in 1..=12u64 {
            let parent = headers[headers.len() - 1];
            let txs = vec![transfer(&chain, parent.digest(), view - 1)];
            let b = child(&store, &chain, &g, &parent, view, txs).await;
            let (s, verdict) = store.deliver(&chain, &bytes(&b)).await.unwrap();
            assert!(verdict.is_ok());
            store = s;
            headers.push(b.header);
        }
        let (store, kept) = store.prune_retained(100, Kept::for_tests(4)).await.unwrap();
        assert_eq!(kept.b, 8);
        assert_eq!(store.retained_from(), Some(8));

        let parent = headers[12];
        let oldest = headers[8].digest();
        let b13 = child(
            &store,
            &chain,
            &g,
            &parent,
            13,
            vec![transfer(&chain, oldest, 12)],
        )
        .await;
        let (store, verdict) = store.certify(&chain, &bytes(&b13), &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), b13.digest());
        let empty = child(&store, &chain, &g, &b13.header, 14, Vec::new()).await;
        let (store, verdict) = store.deliver(&chain, &bytes(&b13)).await.unwrap();
        assert!(verdict.is_ok());
        let (_, verdict) = store.deliver(&chain, &bytes(&empty)).await.unwrap();
        assert!(verdict.is_ok());
    });
}
