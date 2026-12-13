//! The execution-time charge (M1 PR 2d3): the blocks a certification executes, read through
//! the store's public API.

use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use kestrel_execution::state::Changes;
use kestrel_execution::store::Block;
use kestrel_protocol::header::block_digest;

use super::{ExecStore, acct, charge, genesis, h, header, layout};

/// The executed block at `height` on `parent`, with `store`'s roots.
async fn next(store: &ExecStore, parent: &Block, height: u64) -> Block {
    let mut changes = Changes::new();
    changes.insert(acct(height % 8), Some(h("bal", height).to_vec()));
    let parent = block_digest(&parent.header);
    let roots = store
        .propose(&parent, &changes, &[])
        .await
        .unwrap()
        .unwrap();
    Block {
        header: header(
            height,
            &parent,
            height * 250,
            [&roots.receipts_root, &roots.state_root, &roots.history_root],
        ),
        changes,
        receipts: Vec::new(),
    }
}

/// A store holding blocks 1–3 executes 2 blocks to certify block 5 on them, and none for block
/// 3; reopened, its cache is gone and block 5 costs all 5.
#[test]
fn charge_counts_executed_blocks() {
    deterministic::Runner::default().start(|ctx| async move {
        let genesis = genesis(ctx.child("genesis")).await;
        let mut builder =
            ExecStore::create_executed(ctx.child("builder"), &layout("b".into()), genesis.clone())
                .await
                .unwrap();
        let mut chain = Vec::new();
        for height in 1..=5 {
            let parent = chain.last().unwrap_or(&genesis);
            let block = next(&builder, parent, height).await;
            let (b, verdict) = builder
                .certify_executed(block.clone(), Vec::new())
                .await
                .unwrap();
            verdict.unwrap();
            builder = b;
            chain.push(block);
        }
        let mut member =
            ExecStore::create_executed(ctx.child("member"), &layout("m".into()), genesis)
                .await
                .unwrap();
        for block in &chain[..3] {
            let (m, verdict) = member
                .certify_executed(block.clone(), Vec::new())
                .await
                .unwrap();
            verdict.unwrap();
            member = m;
        }
        assert_eq!(charge(&member, &chain).await, 2);
        assert_eq!(charge(&member, &chain[..3]).await, 0);
        drop(member);
        let member = ExecStore::open(ctx.child("reopen"), &layout("m".into()))
            .await
            .unwrap();
        assert_eq!(charge(&member, &chain).await, 5);
    });
}
