//! G1's executed-state cache: at most `MAX_EXECUTED` states in memory, an evicted or lost
//! parent executed again from its ancestry (execution AP5), and foreign branches refused.

use super::{tests::*, *};
use commonware_runtime::Supervisor as _;

async fn created(ctx: &Ctx, blocks: &[Block]) -> TestStore {
    TestStore::create_executed(ctx.child("create"), &layout("node"), blocks[0].clone())
        .await
        .unwrap()
}

/// At most `MAX_EXECUTED` executed states are held, the lowest height evicted first; delivering
/// the evicted block executes it again from the committed state (G1, G5).
#[test]
fn executed_states_capped() {
    run(|ctx| async move {
        let n = MAX_EXECUTED as u64 + 1;
        let blocks = build(&ctx, "ref", &linear(n)).await;
        let store = certify_all(created(&ctx, &blocks).await, &blocks[1..]).await;
        let held = store.pending_blocks();
        assert_eq!(held.len(), MAX_EXECUTED);
        assert_eq!(held[0], (2, digest(&blocks[2])));
        let mut store = store;
        for b in &blocks[1..] {
            store = deliver(store, b).await;
        }
        assert_eq!(tip_height(&store), n);
        assert!(store.pending_blocks().is_empty());
    });
}

/// A certification whose parent's state was evicted, or lost in a restart, executes the parent
/// chain again from the ancestry given, checking each ancestor's roots; without the blocks from
/// the committed height up it is refused with that height, and nothing is held (G1, AP5).
#[test]
fn evicted_state_executed_again() {
    run(|ctx| async move {
        // genesis ← 1 ← … ← 33, and 1 ← 2b.
        let mut specs = linear(MAX_EXECUTED as u64 + 1);
        specs.push((1, 1_002));
        let blocks = build(&ctx, "ref", &specs).await;
        let b2 = blocks[MAX_EXECUTED + 2].clone();
        let store = created(&ctx, &blocks).await;
        let store = certify_all(store, &blocks[1..=MAX_EXECUTED + 1]).await;

        // Evicted: 2b's parent, block 1.
        let (store, verdict) = store.certify(b2.clone(), Vec::new()).await.unwrap();
        assert!(matches!(verdict, Err(Reject::MissingAncestry { from: 1 })));
        let (store, verdict) = store
            .certify(b2.clone(), vec![blocks[1].clone()])
            .await
            .unwrap();
        assert_eq!(verdict.unwrap(), digest(&b2));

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
        for b in &blocks[1..=3] {
            store = deliver(store, b).await;
        }
        assert_eq!(tip_height(&store), 3);
    });
}

/// A block whose branch does not descend from the committed block fails certification and
/// nothing of it is executed or held, with its parent's state never held; a committed block
/// certifies again (G1, Review Focus 4).
#[test]
fn certify_refuses_foreign_branch() {
    run(|ctx| async move {
        // genesis ← 1 ← 2, genesis ← 1b ← 2b ← 3b.
        let specs = [(0, 0), (0, 1), (1, 2), (0, 1_001), (3, 1_002), (4, 1_003)];
        let blocks = build(&ctx, "ref", &specs).await;
        let store = deliver(created(&ctx, &blocks).await, &blocks[1]).await;
        // 3b's ancestry leads down to 1b, a sibling of the committed block 1.
        let (store, verdict) = store
            .certify(blocks[5].clone(), blocks[3..5].to_vec())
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
