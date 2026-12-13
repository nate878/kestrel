//! Real blocks through certification and delivery: BV1 and V before execution, a finalized
//! block that fails them stops the node (BV3), genesis redelivered, and determinism (D1).

use super::testing::{TestStore, layout};
use super::{Error, Reject};
use crate::genesis_tests;
use crate::ledger::{
    execute::{View, execute},
    fixtures::{FUNDS, fresh, sign, tx, wallet},
    validity::{self, BlockReject, Chain},
    validity_tests::{context, leader},
};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use kestrel_crypto::context::Suite;
use kestrel_protocol::{
    block::{BLOCK_MAX, Block, BlockError, context_digest, tx_root},
    genesis::{Genesis, GenesisAccount},
    header::HeaderM1,
    tx::Transaction,
};

/// Four members, and wallet 0 funded without keys.
pub(super) fn genesis() -> Genesis {
    let mut g = genesis_tests::genesis(4, Suite::Composite.id());
    g.accounts.push(GenesisAccount {
        address: wallet(0).address,
        balance: FUNDS,
        keys: None,
    });
    g.accounts
        .sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
    g
}

pub(super) async fn created(
    ctx: &deterministic::Context,
    label: &'static str,
    g: &Genesis,
) -> TestStore {
    TestStore::create(ctx.child(label), &layout(label), &g.encode())
        .await
        .unwrap()
}

/// The committed genesis as marshal delivers it: its header and no transactions.
pub(super) async fn genesis_block(store: &TestStore) -> Block {
    let retained = store.retained(0).await.unwrap().unwrap();
    Block {
        header: HeaderM1::decode(&retained.header).unwrap(),
        context: Vec::new(),
        txs: Vec::new(),
    }
}

/// Wallet 0's transfer of 1 to a fresh account naming `recent`, with its first-send keys at
/// nonce 0.
pub(super) fn transfer(chain: &Chain, recent: Digest, nonce: u64) -> Transaction {
    let w = wallet(0);
    let mut t = tx(&w, nonce, fresh(1), 1, 0, nonce == 0);
    t.chain_id = chain.params().chain_id;
    t.recent = recent;
    sign(&w, &mut t);
    t
}

/// A valid block at `view` on `parent`, 250 ms after it, whose state `store` holds, with
/// `txs`: its roots are what the store's execution gives.
pub(super) async fn child(
    store: &TestStore,
    chain: &Chain,
    g: &Genesis,
    parent: &HeaderM1,
    view: u64,
    txs: Vec<Transaction>,
) -> Block {
    let at = parent.timestamp_ms + 250;
    child_at(store, chain, g, (parent, at), view, txs).await
}

/// As [`child`], at `timestamp_ms`.
pub(super) async fn child_at(
    store: &TestStore,
    chain: &Chain,
    g: &Genesis,
    (parent, timestamp_ms): (&HeaderM1, u64),
    view: u64,
    txs: Vec<Transaction>,
) -> Block {
    let context = context(view, &leader(g, view), &parent.digest());
    child_in(store, chain, (parent, timestamp_ms), context, txs).await
}

/// As [`child_at`], under the given context bytes.
pub(super) async fn child_in(
    store: &TestStore,
    chain: &Chain,
    (parent, timestamp_ms): (&HeaderM1, u64),
    context: Vec<u8>,
    txs: Vec<Transaction>,
) -> Block {
    let mut block = Block {
        header: HeaderM1 {
            chain_id: chain.params().chain_id,
            height: parent.height + 1,
            epoch: 0,
            timestamp_ms,
            parent: parent.digest(),
            tx_root: tx_root(&txs),
            receipts_root: parent.receipts_root,
            state_root: parent.state_root,
            history_root: parent.history_root,
            next_committee: [0; 32].into(),
            context_digest: context_digest(&context),
        },
        context,
        txs,
    };
    let payout = validity::check(chain, &block, parent).unwrap();
    let key = (parent.height, parent.digest());
    let view = View {
        state: &store.state,
        parent: store.pending.get(&key).map(|p| &p.state),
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
    let roots = store
        .propose(&parent.digest(), &executed.changes, &executed.receipts)
        .await
        .unwrap()
        .unwrap();
    block.header.state_root = roots.state_root;
    block.header.receipts_root = roots.receipts_root;
    block.header.history_root = roots.history_root;
    block
}

pub(super) fn bytes(b: &Block) -> Vec<u8> {
    b.encode().unwrap()
}

/// The protocol genesis marshal delivers again is answered with nothing changed.
#[test]
fn genesis_redelivered_is_accepted() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let (store, verdict) = store.deliver(&chain, &bytes(&genesis)).await.unwrap();
        assert!(verdict.is_ok());
        assert_eq!(store.published().tip().header.digest, genesis.digest());
    });
}

/// A held state, committed (genesis) or cached, answers only for its own block: the same header
/// with another body, or bytes over the block bound, is refused before any lookup and changes
/// nothing; delivered, another body stops the node (G1, G5).
#[test]
fn another_body_under_a_held_header_refused() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let mut store = created(&ctx, "node", &g).await;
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
        let (s, verdict) = store.certify(&chain, &bytes(&b1), &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), b1.digest());
        store = s;
        for (held, label) in [(&genesis, "committed"), (&b1, "cached")] {
            let mut other = held.clone();
            other.txs = vec![transfer(&chain, genesis.digest(), 1)];
            let mut oversized = bytes(held);
            oversized.resize(BLOCK_MAX + 1, 0);
            for (block, refusal) in [(bytes(&other), "body"), (oversized, "size")] {
                let (s, verdict) = store.certify(&chain, &block, &[]).await.unwrap();
                store = s;
                let ok = matches!(
                    (refusal, &verdict),
                    ("body", Err(Reject::Invalid(BlockReject::TxRoot)))
                        | ("size", Err(Reject::Block(BlockError::TooLong(_))))
                );
                assert!(ok, "{label}: {refusal}: {verdict:?}");
                assert_eq!(store.pending.len(), 1, "{label}: {refusal}");
            }
        }
        let mut other = b1.clone();
        other.txs = vec![transfer(&chain, genesis.digest(), 1)];
        let stopped = store.deliver(&chain, &bytes(&other)).await;
        assert!(matches!(stopped, Err(Error::Corrupt(_))), "cached");
        let store = created(&ctx, "fresh", &g).await;
        let mut other = genesis.clone();
        other.txs = vec![transfer(&chain, genesis.digest(), 0)];
        let stopped = store.deliver(&chain, &bytes(&other)).await;
        assert!(matches!(stopped, Err(Error::Corrupt(_))), "committed");
    });
}

/// G5 step 2 comes first: a gap is refused whatever its body.
#[test]
fn delivery_refuses_a_gap_before_its_body() {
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
        let mut b2 = child(
            &store,
            &chain,
            &g,
            &b1.header,
            2,
            vec![transfer(&chain, b1.digest(), 1)],
        )
        .await;
        b2.txs = vec![transfer(&chain, genesis.digest(), 5)];
        let (_, verdict) = store.deliver(&chain, &bytes(&b2)).await.unwrap();
        assert!(matches!(verdict, Err(Reject::Height)));
    });
}

/// A valid block certifies and finalizes from its cached state, and the next finalizes without
/// certification; a wrong root is refused.
#[test]
fn real_blocks_certify_and_finalize() {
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
        let mut wrong = b1.clone();
        wrong.header.state_root = [9; 32].into();
        let (store, verdict) = store.certify(&chain, &bytes(&wrong), &[]).await.unwrap();
        assert!(matches!(verdict, Err(Reject::StateRoot)));
        assert!(store.pending.is_empty());
        let (store, verdict) = store.certify(&chain, &bytes(&b1), &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), b1.digest());

        let (store, verdict) = store.deliver(&chain, &bytes(&b1)).await.unwrap();
        assert!(verdict.is_ok());
        let b2 = child(
            &store,
            &chain,
            &g,
            &b1.header,
            2,
            vec![transfer(&chain, b1.digest(), 1)],
        )
        .await;
        let (store, verdict) = store.deliver(&chain, &bytes(&b2)).await.unwrap();
        assert!(verdict.is_ok());
        assert_eq!(store.published().tip().header.digest, b2.digest());
    });
}

/// BV3: a finalized block that fails BV1 or V is corruption, and certification refuses it.
#[test]
fn finalized_invalid_block_stops() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let good = child(
            &store,
            &chain,
            &g,
            &genesis.header,
            1,
            vec![transfer(&chain, genesis.digest(), 0)],
        )
        .await;

        // V3: nonce 1 where the sender's is 0, its body still bound to its header.
        let mut bad_tx = good.clone();
        bad_tx.txs = vec![transfer(&chain, genesis.digest(), 1)];
        bad_tx.header.tx_root = tx_root(&bad_tx.txs);
        // BV1: the leader of another view.
        let mut bad_leader = good.clone();
        bad_leader.context = context(1, &leader(&g, 2), &genesis.digest());
        bad_leader.header.context_digest = context_digest(&bad_leader.context);
        assert_ne!(leader(&g, 1), leader(&g, 2));

        let mut store = store;
        for (what, block) in [("tx", bad_tx), ("leader", bad_leader)] {
            let (next, verdict) = store.certify(&chain, &bytes(&block), &[]).await.unwrap();
            let refused = matches!(
                (what, &verdict),
                ("tx", Err(Reject::Invalid(BlockReject::Tx(_))))
                    | ("leader", Err(Reject::Invalid(BlockReject::Context(_))))
            );
            assert!(refused, "{what}: {verdict:?}");
            let stopped = next.deliver(&chain, &bytes(&block)).await;
            assert!(matches!(stopped, Err(Error::Corrupt(_))), "{what}");
            store = created(&ctx, what, &g).await;
        }
    });
}

/// D1: a chain of 1,000 blocks, built and finalized on one store, is certified and finalized by
/// a second from the same genesis: every root it executes equals the first's.
#[test]
fn execution_is_deterministic() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let mut first = created(&ctx, "first", &g).await;
        let mut second = created(&ctx, "second", &g).await;
        let mut parent = genesis_block(&first).await.header;
        for view in 1..=1_000 {
            let txs = vec![transfer(&chain, parent.digest(), view - 1)];
            let b = child(&first, &chain, &g, &parent, view, txs).await;
            let (next, verdict) = first.deliver(&chain, &bytes(&b)).await.unwrap();
            assert!(verdict.is_ok());
            first = next;
            let (next, verdict) = second.certify(&chain, &bytes(&b), &[]).await.unwrap();
            assert_eq!(verdict.unwrap(), b.digest(), "view {view}");
            let (next, verdict) = next.deliver(&chain, &bytes(&b)).await.unwrap();
            assert!(verdict.is_ok());
            second = next;
            parent = b.header;
        }
        assert_eq!(first.published().tip(), second.published().tip());
    });
}
