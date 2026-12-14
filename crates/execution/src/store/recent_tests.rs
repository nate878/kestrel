//! V2 (execution spec): a transaction's `recent` names an ancestor of its block, genesis
//! included, less than 600,000 ms older, found in this call's executed blocks, the cache or the
//! index of committed headers (decision 0038).

use super::handover_tests::{B, X, chain as handover_chain, hand_over};
use super::real_tests::{bytes, child, child_at, created, genesis, genesis_block, transfer};
use super::recent::Index;
use super::testing::{TestStore, layout};
use super::{Block, Error, Header, Kept, Reject};
use crate::ledger::execute::{View, execute};
use crate::ledger::validity::RECENT_HEIGHTS;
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

/// A header at `height` on `parent`, whose digest is its height's.
fn linked(height: u64, parent: Digest) -> Header {
    let d = |i: u64| Digest::from(super::testing::h("index", i));
    Header {
        height,
        parent,
        tx_root: d(0),
        receipts_root: d(0),
        state_root: d(0),
        history_root: d(0),
        next_committee: d(0),
        timestamp_ms: height * 50,
        digest: d(height),
    }
}

/// The index holds a run of linked headers, one per height, and at most `RECENT_HEIGHTS` of
/// them; a header off the run's parent or height is corruption (decision 0038).
#[test]
fn index_rebuild_refuses_broken_links() {
    let mut index = Index::default();
    let mut parent = Digest::from([0; 32]);
    for height in 1..=RECENT_HEIGHTS + 5 {
        let header = linked(height, parent);
        index.push(&header).unwrap();
        parent = header.digest;
    }
    assert_eq!(index.range(), Some((6, RECENT_HEIGHTS + 5)));
    assert!(index.get(5).is_none());
    assert_eq!(index.get(6).unwrap().digest, linked(6, parent).digest);

    let next = RECENT_HEIGHTS + 6;
    let off_parent = linked(next, Digest::from([7; 32]));
    assert!(matches!(index.push(&off_parent), Err(Error::Corrupt(_))));
    let skipped = linked(next + 1, parent);
    assert!(matches!(index.push(&skipped), Err(Error::Corrupt(_))));
    assert_eq!(index.range(), Some((6, RECENT_HEIGHTS + 5)));
}

/// After a restart, the index rebuilt from the archive answers V2 for committed ancestors:
/// an ancestor and genesis certify, a committed block's sibling is refused, and the index
/// goes on growing at commit.
#[test]
fn recent_index_rebuilt_at_open() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let mut store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let mut headers = vec![genesis.header];
        let mut sibling = None;
        for view in 1..=12u64 {
            let parent = headers[headers.len() - 1];
            if view == 5 {
                sibling = Some(child(&store, &chain, &g, &parent, 105, Vec::new()).await);
            }
            let txs = vec![transfer(&chain, parent.digest(), view - 1)];
            let b = child(&store, &chain, &g, &parent, view, txs).await;
            let (s, verdict) = store.deliver(&chain, &bytes(&b)).await.unwrap();
            assert!(verdict.is_ok());
            store = s;
            headers.push(b.header);
        }
        let sibling = sibling.unwrap().digest();
        drop(store);
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        assert_eq!(store.recent.range(), Some((0, 12)));

        let tip = headers[12];
        let naming = |recent: Digest| transfer(&chain, recent, 12);
        let off = child(&store, &chain, &g, &tip, 13, vec![naming(sibling)]).await;
        let (store, verdict) = store.certify(&chain, &bytes(&off), &[]).await.unwrap();
        assert!(matches!(
            verdict,
            Err(Reject::Invalid(BlockReject::Recent { index: 0 }))
        ));
        let to_genesis = child(&store, &chain, &g, &tip, 13, vec![naming(genesis.digest())]);
        let to_genesis = to_genesis.await;
        let (store, verdict) = store
            .certify(&chain, &bytes(&to_genesis), &[])
            .await
            .unwrap();
        assert_eq!(verdict.unwrap(), to_genesis.digest());
        let b13 = child(
            &store,
            &chain,
            &g,
            &tip,
            14,
            vec![naming(headers[3].digest())],
        )
        .await;
        let (store, verdict) = store.certify(&chain, &bytes(&b13), &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), b13.digest());

        let (store, verdict) = store.deliver(&chain, &bytes(&b13)).await.unwrap();
        assert!(verdict.is_ok());
        assert_eq!(store.recent.range(), Some((0, 13)));
        let b14 = child(
            &store,
            &chain,
            &g,
            &b13.header,
            15,
            vec![transfer(&chain, b13.digest(), 13)],
        );
        let b14 = b14.await;
        let (_, verdict) = store.certify(&chain, &bytes(&b14), &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), b14.digest());
    });
}

/// The store a handover's `finish` opens holds the index of every committed header the archive
/// holds, b … X, and keeps it through the next commit (Y5, decision 0038).
#[test]
fn index_covers_the_archive_after_handover() {
    super::testing::run(|ctx| async move {
        let chain = handover_chain(&ctx, "index", false).await;
        let (store, _) = hand_over(&ctx, &chain, X, B, None, "a").await.unwrap();
        assert_eq!(store.retained_from(), Some(B));
        assert_eq!(store.recent.range(), Some((B, X)));
        let store =
            super::testing::extend(store, &chain.blocks[X as usize + 1..=X as usize + 1]).await;
        assert_eq!(store.recent.range(), Some((B, X + 1)));
    });
}

/// The index answers by digest with the committed block's time (network T2; decision 0039):
/// after pushes and a trim, and, in a store, after commits and a reopen.
#[test]
fn committed_recent_by_digest() {
    let mut index = Index::default();
    let mut parent = Digest::from([0; 32]);
    let mut digests = Vec::new();
    for height in 1..=RECENT_HEIGHTS + 5 {
        let header = linked(height, parent);
        index.push(&header).unwrap();
        parent = header.digest;
        digests.push(header.digest);
    }
    assert_eq!(index.time_of(&digests[5]), Some(6 * 50));
    assert_eq!(index.time_of(&digests[4]), None, "trimmed");
    assert_eq!(index.time_of(&parent), Some((RECENT_HEIGHTS + 5) * 50));
    assert_eq!(index.time_of(&Digest::from([9; 32])), None);

    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let b1 = child(&store, &chain, &g, &genesis.header, 1, Vec::new()).await;
        // Certified is not committed: the index holds b1 only once it is delivered.
        let (store, verdict) = store.certify(&chain, &bytes(&b1), &[]).await.unwrap();
        assert!(verdict.is_ok());
        assert_eq!(store.committed_recent(&b1.digest()), None);
        let (store, verdict) = store.deliver(&chain, &bytes(&b1)).await.unwrap();
        assert!(verdict.is_ok());
        let at = |s: &TestStore| {
            (
                s.committed_recent(&genesis.digest()),
                s.committed_recent(&b1.digest()),
            )
        };
        let want = (
            Some(genesis.header.timestamp_ms),
            Some(b1.header.timestamp_ms),
        );
        assert_eq!(at(&store), want);
        drop(store);
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        assert_eq!(at(&store), want);
        assert_eq!(store.committed_recent(&Digest::from([9; 32])), None);
    });
}
