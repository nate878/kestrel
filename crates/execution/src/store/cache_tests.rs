//! G1's executed-state cache: at most `MAX_EXECUTED` states in memory, an evicted or lost
//! parent executed again from its ancestry (execution AP5), and foreign branches refused.

use super::{tests::*, *};
use commonware_runtime::Supervisor as _;

async fn created(ctx: &Ctx, blocks: &[Block]) -> TestStore {
    TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap()
}

/// Every held block's parent is held or committed, as CW requires to stage on it, and at most
/// `MAX_EXECUTED` are held.
fn assert_closed(store: &TestStore) {
    let applied = store.published().tip().header.digest;
    assert!(store.pending.len() <= MAX_EXECUTED);
    for ((height, _), p) in &store.pending {
        let parent = (height - 1, p.header.parent);
        assert!(
            p.header.parent == applied || store.pending.contains_key(&parent),
            "block at {height} is held without its parent"
        );
    }
}

/// At most `MAX_EXECUTED` executed states are held. Past it a leaf is evicted, lowest height
/// first: a stale fork's leaf before the chain, and in one chain the newest block. Delivering
/// an evicted block executes it again from the committed state (G1, G5).
#[test]
fn executed_states_capped() {
    run(|ctx| async move {
        // genesis ← 1 ← … ← 33, and 1 ← 2b.
        let n = MAX_EXECUTED + 1;
        let mut specs = linear(n as u64);
        specs.push((1, 1_002));
        let blocks = build(&ctx, "ref", &specs).await;
        let chain: Vec<_> = (1..n).map(|i| (i as u64, digest(&blocks[i]))).collect();
        let store = certify_all(created(&ctx, &blocks).await, &blocks[1..n]).await;
        assert_eq!(store.pending_blocks(), chain);
        let store = certify(store, &blocks[n + 1]).await;
        assert_eq!(store.pending_blocks(), chain);
        let store = certify(store, &blocks[n]).await;
        assert_eq!(store.pending_blocks(), chain);
        assert_closed(&store);
        let mut store = store;
        for b in &blocks[1..=n] {
            store = deliver(store, b).await;
        }
        assert_eq!(tip_height(&store), n as u64);
        assert!(store.pending_blocks().is_empty());
    });
}

/// A certification whose parent's state was evicted, or lost in a restart, executes the parent
/// chain again from the ancestry given, from the nearest held state up, checking each
/// ancestor's roots. Without the blocks it is refused with the height to start from, and a bad
/// ancestor fails it; neither holds anything. A chain longer than the cache certifies block by
/// block (G1, AP5).
#[test]
fn evicted_state_executed_again() {
    run(|ctx| async move {
        let n = MAX_EXECUTED + 4;
        let blocks = build(&ctx, "ref", &linear(n as u64)).await;
        let mut store = created(&ctx, &blocks).await;
        for i in 1..=n {
            let (s, verdict) = store.certify(blocks[i].clone(), Vec::new()).await.unwrap();
            store = s;
            if i <= MAX_EXECUTED + 1 {
                assert_eq!(verdict.unwrap(), digest(&blocks[i]), "{i}");
            } else {
                // The parent was evicted: the node fetches from the committed height up.
                assert!(
                    matches!(verdict, Err(Reject::MissingAncestry { from: 1 })),
                    "{i}"
                );
                let (s, verdict) = store
                    .certify(blocks[i].clone(), blocks[1..i].to_vec())
                    .await
                    .unwrap();
                store = s;
                assert_eq!(verdict.unwrap(), digest(&blocks[i]), "{i}");
            }
            assert_closed(&store);
        }

        // Lost in a restart: block 3 needs blocks 1 and 2 again, oldest first.
        drop(store);
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        let (store, verdict) = store
            .certify(blocks[3].clone(), vec![blocks[2].clone()])
            .await
            .unwrap();
        assert!(matches!(verdict, Err(Reject::MissingAncestry { from: 1 })));
        let mut bad = blocks[1].clone();
        bad.changes = changes(999);
        let (store, verdict) = store
            .certify(blocks[3].clone(), vec![bad, blocks[2].clone()])
            .await
            .unwrap();
        assert!(matches!(verdict, Err(Reject::StateRoot)));
        assert!(store.pending_blocks().is_empty());
        let (store, verdict) = store
            .certify(blocks[3].clone(), blocks[1..3].to_vec())
            .await
            .unwrap();
        assert_eq!(verdict.unwrap(), digest(&blocks[3]));
        assert_eq!(
            store.pending_blocks(),
            (1..=3)
                .map(|i| (i, digest(&blocks[i as usize])))
                .collect::<Vec<_>>()
        );
        let mut store = store;
        for b in &blocks[1..=n] {
            store = deliver(store, b).await;
        }
        assert_eq!(tip_height(&store), n as u64);
    });
}

/// A block whose branch does not descend from the committed block fails certification, and
/// nothing of it is executed or held, its fork's states having been dropped when the competing
/// block committed; a committed block certifies again (G1, Review Focus 4).
#[test]
fn certify_refuses_foreign_branch() {
    run(|ctx| async move {
        // genesis ← 1 ← 2, genesis ← 1b ← 2b ← 3b.
        let specs = [(0, 0), (0, 1), (1, 2), (0, 1_001), (3, 1_002), (4, 1_003)];
        let blocks = build(&ctx, "ref", &specs).await;
        // 1b and 2b are certified, then dropped when the competing block 1 commits.
        let store = certify_all(created(&ctx, &blocks).await, &blocks[3..5]).await;
        let store = deliver(store, &blocks[1]).await;
        assert!(store.pending_blocks().is_empty());
        // 3b's ancestry leads down to 1b, a sibling of the committed block 1. The walk refuses
        // it before anything runs: 2b's changes are wrong, and executing it would fail its root.
        let mut bad = blocks[4].clone();
        bad.changes = changes(999);
        let (store, verdict) = store
            .certify(blocks[5].clone(), vec![blocks[3].clone(), bad])
            .await
            .unwrap();
        assert!(matches!(verdict, Err(Reject::ForeignBranch)));
        assert!(store.pending_blocks().is_empty());
        let mut store = deliver(store, &blocks[2]).await;
        for (i, foreign) in [(2, false), (1, false), (0, false), (4, true), (3, true)] {
            let (s, verdict) = store.certify(blocks[i].clone(), Vec::new()).await.unwrap();
            store = s;
            match verdict {
                Ok(d) => assert!(!foreign && d == digest(&blocks[i]), "{i}"),
                Err(r) => assert!(foreign && matches!(r, Reject::ForeignBranch), "{i}: {r:?}"),
            }
        }
        assert!(store.pending_blocks().is_empty());
    });
}
