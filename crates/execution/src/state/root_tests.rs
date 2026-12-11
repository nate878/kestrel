//! Storage spec Q2: wallet-trust T9 (a), (b), (d), (e) and (f). T9 (c), a node synced from a
//! snapshot, comes with sync (storage spec Y1).

use super::tests::*;
use super::*;
use commonware_runtime::{Strategizer as _, Supervisor as _};
use commonware_storage::translator::{EightCap, TwoCap};

// ---- Q2 and T9: root equivalence ----

/// T9 (e), the reference: the chain replayed in full from genesis twice gives the same roots.
#[test]
fn t9_replay_from_genesis() {
    run(|ctx| async move {
        let a = run_chain(ctx.child("a"), &layout::<EightCap>("a"), |_| false).await;
        let b = run_chain(ctx.child("b"), &layout::<EightCap>("b"), |_| false).await;
        assert_eq!(a, b);
        assert_eq!(a.len() as u64, BLOCKS + 1);
    });
}

/// T9 (a): CW's batch keeps staged writes in a key-ordered map, so the order of `write` calls
/// cannot change a root.
#[test]
fn t9_permuted_staging_order() {
    run(|ctx| async move {
        let mut fwd = State::create(ctx.child("f"), &layout::<EightCap>("f"), &genesis())
            .await
            .unwrap();
        let mut rev = State::create(ctx.child("r"), &layout::<EightCap>("r"), &genesis())
            .await
            .unwrap();
        for n in 1..=4 {
            let c: Vec<_> = block(n).into_iter().collect();
            let mut bf = fwd.db.new_batch();
            for (k, v) in c.iter().cloned() {
                bf = bf.write(k, v);
            }
            let mut br = rev.db.new_batch();
            for (k, v) in c.iter().rev().cloned() {
                br = br.write(k, v);
            }
            let (mf, mr) = (
                bf.merkleize(&fwd.db).await.unwrap(),
                br.merkleize(&rev.db).await.unwrap(),
            );
            assert_eq!(mf.root(), mr.root(), "block {n}");
            assert_eq!(
                fwd.stage(None, &block(n)).await.unwrap().root(),
                mf.root(),
                "block {n}"
            );
            fwd = fwd.apply(mf).await.unwrap();
            rev = rev.apply(mr).await.unwrap();
            assert_eq!(fwd.root(), rev.root(), "block {n}");
        }
    });
}

/// T9 (b): a restart mid-chain gives the same roots as an uninterrupted run.
#[test]
fn t9_restart_mid_chain() {
    run(|ctx| async move {
        let reference = run_chain(ctx.child("ref"), &layout::<EightCap>("ref"), |_| false).await;
        let l = layout::<EightCap>("node");
        let mut state = State::create(ctx.child("n0"), &l, &genesis())
            .await
            .unwrap();
        let mut roots = vec![state.root()];
        for n in 1..=BLOCKS {
            if n == BLOCKS / 2 {
                drop(state);
                state = State::open(ctx.child("n1"), &l).await.unwrap();
                assert_eq!(state.root(), roots[roots.len() - 1]);
            }
            let batch = state.stage(None, &block(n)).await.unwrap();
            state = state.apply(batch).await.unwrap();
            roots.push(state.root());
        }
        assert_eq!(roots, reference);
    });
}

/// T9 (d): pruning after every block leaves every root unchanged.
#[test]
fn t9_with_and_without_pruning() {
    run(|ctx| async move {
        // Enough blocks that whole bitmap chunks fall below the inactivity floor.
        let (plain, start) =
            run_chain_n(ctx.child("p"), &layout::<EightCap>("p"), 400, |_| false).await;
        let (pruned, pruned_start) =
            run_chain_n(ctx.child("q"), &layout::<EightCap>("q"), 400, |_| true).await;
        assert_eq!(start, 0);
        assert!(pruned_start > 0, "nothing was pruned");
        assert_eq!(plain, pruned);
    });
}

/// T9 (f): two translators, and the sequential and parallel strategies, give the same roots.
#[test]
fn t9_translators_and_strategies() {
    run(|ctx| async move {
        let eight = run_chain(ctx.child("e"), &layout::<EightCap>("e"), |_| false).await;
        let two = run_chain(ctx.child("t"), &layout::<TwoCap>("t"), |_| false).await;
        let rayon = Layout {
            prefix: "r".into(),
            translator: EightCap,
            strategy: ctx.strategy(NZUsize!(4)),
        };
        let parallel = run_chain(ctx.child("r"), &rayon, |_| false).await;
        assert_eq!(eight, two);
        assert_eq!(eight, parallel);
    });
}
