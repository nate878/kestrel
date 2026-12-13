//! Real blocks refused through the store's own calls: another chain's rules or block, a
//! genesis with context bytes, a malformed body behind a gap, and a tampered ancestor; and a
//! block's tip paid to its leader's payout after the archive is pruned.

use super::real_tests::{bytes, child, created, genesis, genesis_block, transfer};
use super::testing::{TestStore, layout};
use super::{Error, Kept, Reject};
use crate::ledger::{
    fixtures::{fresh, sign, tx, wallet},
    records::{BalanceLeaf, leaf_key},
    validity::{self, BlockReject, Chain},
};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use kestrel_crypto::address::Address;
use kestrel_protocol::{block::Block, tx::Transaction};

/// Another chain's rules are refused before any lookup, on the cached block itself; a block
/// carrying that chain's ID on this chain's genesis is refused under its own rules, since its
/// parent is not that chain's; delivered, it stops the node.
#[test]
fn another_chain_refused() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let mut other_genesis = g.clone();
        other_genesis.fee_per_byte += 1;
        let other = Chain::of(&other_genesis.encode()).unwrap();
        assert_ne!(other.params().chain_id, chain.params().chain_id);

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
        let (store, verdict) = store.certify(&other, &bytes(&b1), &[]).await.unwrap();
        assert!(matches!(
            verdict,
            Err(Reject::Invalid(BlockReject::ChainId))
        ));

        let mut foreign = b1.clone();
        foreign.header.chain_id = other.params().chain_id;
        let (store, verdict) = store.certify(&other, &bytes(&foreign), &[]).await.unwrap();
        assert!(matches!(
            verdict,
            Err(Reject::Invalid(BlockReject::ChainId))
        ));
        assert_eq!(store.pending.len(), 1);
        let stopped = store.deliver(&other, &bytes(&foreign)).await;
        assert!(matches!(stopped, Err(Error::Corrupt(_))));
    });
}

/// Genesis carries no context bytes (protocol, Block): the committed genesis with any is
/// refused, and delivered it stops the node.
#[test]
fn genesis_context_must_be_empty() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let mut genesis = genesis_block(&store).await;
        genesis.context = vec![7];
        let (store, verdict) = store.certify(&chain, &bytes(&genesis), &[]).await.unwrap();
        assert!(matches!(
            verdict,
            Err(Reject::Invalid(BlockReject::ContextDigest))
        ));
        let stopped = store.deliver(&chain, &bytes(&genesis)).await;
        assert!(matches!(stopped, Err(Error::Corrupt(_))));
    });
}

/// A gap is refused from its header alone, so a malformed body behind it is too; the same
/// malformed body at the next height stops the node (G5, BV3).
#[test]
fn malformed_body_behind_a_gap_refused() {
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
        let b2 = child(
            &store,
            &chain,
            &g,
            &b1.header,
            2,
            vec![transfer(&chain, genesis.digest(), 1)],
        )
        .await;
        let malformed = |b: &Block| {
            let mut bytes = bytes(b);
            bytes.push(0);
            bytes
        };
        let (store, verdict) = store.deliver(&chain, &malformed(&b2)).await.unwrap();
        assert!(matches!(verdict, Err(Reject::Height)));
        let stopped = store.deliver(&chain, &malformed(&b1)).await;
        assert!(matches!(stopped, Err(Error::Corrupt(_))));
    });
}

/// Ancestry is bound as it executes: an ancestor with another body or another context under
/// its header is refused, and nothing is held or written. The walk by headers comes first, so
/// a tampered ancestor above a missing one is refused as missing (Codex 2d1 round 2).
#[test]
fn tampered_ancestry_refused() {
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
        let b2 = child(
            &store,
            &chain,
            &g,
            &b1.header,
            2,
            vec![transfer(&chain, genesis.digest(), 1)],
        )
        .await;
        let (store, verdict) = store.certify(&chain, &bytes(&b2), &[]).await.unwrap();
        assert!(verdict.is_ok());
        let b3 = child(
            &store,
            &chain,
            &g,
            &b2.header,
            3,
            vec![transfer(&chain, genesis.digest(), 2)],
        )
        .await;
        drop(store);
        let mut store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        let wal = store.wal.newest();

        let mut other_body = b1.clone();
        other_body.txs = vec![transfer(&chain, genesis.digest(), 1)];
        let mut other_context = b1.clone();
        other_context.context.push(0);
        for (ancestor, refusal) in [(other_body, "body"), (other_context, "context")] {
            let ancestry = [bytes(&ancestor)];
            let (s, verdict) = store.certify(&chain, &bytes(&b2), &ancestry).await.unwrap();
            store = s;
            let ok = matches!(
                (refusal, &verdict),
                ("body", Err(Reject::Invalid(BlockReject::TxRoot)))
                    | ("context", Err(Reject::Invalid(BlockReject::ContextDigest)))
            );
            assert!(ok, "{refusal}: {verdict:?}");
            assert!(store.pending.is_empty(), "{refusal}");
            assert_eq!(store.wal.newest(), wal, "{refusal}");
        }
        let mut tampered_b2 = b2.clone();
        tampered_b2.txs = vec![transfer(&chain, genesis.digest(), 0)];
        let (s, verdict) = store
            .certify(&chain, &bytes(&b3), &[bytes(&tampered_b2)])
            .await
            .unwrap();
        store = s;
        assert!(
            matches!(verdict, Err(Reject::MissingAncestry { from: 1 })),
            "{verdict:?}"
        );
        assert!(store.pending.is_empty());
        assert_eq!(store.wal.newest(), wal);
        let (_, verdict) = store
            .certify(&chain, &bytes(&b2), &[bytes(&b1)])
            .await
            .unwrap();
        assert_eq!(verdict.unwrap(), b2.digest());
    });
}

/// Wallet 0's transfer at `nonce` naming `recent` and paying `tip`.
fn tipped(chain: &Chain, recent: Digest, nonce: u64, tip: u64) -> Transaction {
    let w = wallet(0);
    let mut t = tx(&w, nonce, fresh(1), 1, tip, nonce == 0);
    t.chain_id = chain.params().chain_id;
    t.recent = recent;
    sign(&w, &mut t);
    t
}

async fn balance(store: &TestStore, account: &Address) -> u64 {
    let value = store
        .state()
        .get_at(None, &leaf_key(account))
        .await
        .unwrap();
    BalanceLeaf::decode(&value.unwrap()).unwrap().balance
}

/// After the archive is pruned below the committed block, the next real block still finalizes
/// on the committed header the archive keeps, and its tip is credited to its leader's genesis
/// payout (E3).
#[test]
fn tip_paid_after_prune() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis();
        let chain = Chain::of(&g.encode()).unwrap();
        let mut store = created(&ctx, "node", &g).await;
        let mut parent = genesis_block(&store).await.header;
        for view in 1..=12 {
            let b = child(
                &store,
                &chain,
                &g,
                &parent,
                view,
                vec![tipped(&chain, parent.digest(), view - 1, 5)],
            );
            let b = b.await;
            let (s, verdict) = store.deliver(&chain, &bytes(&b)).await.unwrap();
            assert!(verdict.is_ok());
            store = s;
            parent = b.header;
        }
        let (store, kept) = store.prune_retained(100, Kept::for_tests(4)).await.unwrap();
        assert_eq!(kept.b, 8);
        assert_eq!(store.retained_from(), Some(8));

        let b = child(
            &store,
            &chain,
            &g,
            &parent,
            13,
            vec![tipped(&chain, parent.digest(), 12, 7)],
        )
        .await;
        let payout = validity::check(&chain, &b, &parent).unwrap();
        let before = balance(&store, &payout).await;
        let (store, verdict) = store.deliver(&chain, &bytes(&b)).await.unwrap();
        assert!(verdict.is_ok());
        assert_eq!(balance(&store, &payout).await, before + 7);
    });
}
