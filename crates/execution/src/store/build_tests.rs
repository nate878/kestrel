//! BP2: the leader's block, built from a pool on a held parent, certified by its own store
//! before it is returned (decision 0038, D-3).

use super::EMPTY_PAST;
use super::Reject;
use super::real_tests::{bytes, child, created, genesis_block};
use super::testing::TestStore;
use super::testing::layout;
use crate::genesis_tests;
use crate::ledger::{
    fixtures::{FUNDS, Wallet, fresh, sign},
    validity::{self, Chain},
    validity_tests::{context, leader},
};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use kestrel_crypto::{
    address::Address,
    composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN},
    context::Suite,
};
use kestrel_protocol::{
    block::{BLOCK_MAX, Block, MAX_TXS},
    genesis::{Genesis, GenesisAccount},
    header::HeaderM1,
    tx::{Keys, Transaction, Transfer},
};

/// Wallet `i`, from a seed of its index's two bytes.
fn wallet(i: u16) -> Wallet {
    let mut seed = [0x31; 64];
    seed[..2].copy_from_slice(&i.to_be_bytes());
    let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending).unwrap();
    let recovery = [0x9a; 32];
    let address = Address::wallet_account_from_fingerprint(&key.public_key(), &recovery);
    Wallet {
        key,
        recovery,
        address,
    }
}

/// Four members, and wallets 0 … `n − 1` funded without keys.
fn genesis(n: u16) -> Genesis {
    let mut g = genesis_tests::genesis(4, Suite::Composite.id());
    for i in 0..n {
        g.accounts.push(GenesisAccount {
            address: wallet(i).address,
            balance: FUNDS,
            keys: None,
        });
    }
    g.accounts
        .sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
    g
}

/// A signed transfer from `w` on `chain`, naming `recent`, with first-send keys at nonce 0.
fn send(
    chain: &Chain,
    w: &Wallet,
    nonce: u64,
    amount: u64,
    tip: u64,
    recent: Digest,
) -> Transaction {
    let mut t = Transaction {
        chain_id: chain.params().chain_id,
        sender: w.address,
        nonce,
        recent,
        max_fee_per_byte: chain.params().fee_per_byte,
        tip,
        keys: (nonce == 0).then(|| Keys {
            public_key: *w.key.public_key().as_bytes(),
            recovery: w.recovery,
        }),
        transfer: Transfer {
            recipient: fresh(1),
            amount,
            reference: 0,
        },
        signature: [0; SIGNATURE_LEN],
    };
    sign(w, &mut t);
    t
}

/// The block `store` builds at view 1 on genesis from `pool`, decoded.
async fn build_on_genesis(
    store: TestStore,
    chain: &Chain,
    g: &Genesis,
    pool: &[Transaction],
) -> (TestStore, Result<Vec<u8>, Reject>, HeaderM1) {
    let parent = genesis_block(&store).await.header;
    let ctx = context(1, &leader(g, 1), &parent.digest());
    let at = parent.timestamp_ms + 250;
    let (store, built) = store
        .build(chain, &parent.digest(), &ctx, at, pool)
        .await
        .unwrap();
    (store, built, parent)
}

/// Every Review Focus 2 candidate is skipped and the rest are built in BP2's order; the block
/// passes BV1, is held certified, delivers, and is built the same twice (D1).
#[test]
fn builds_valid_blocks() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(5);
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let gd = genesis_block(&store).await.digest();
        let w: Vec<Wallet> = (0..5).map(wallet).collect();

        let w1_first = send(&chain, &w[1], 0, 1, 0, gd);
        let mut bad_signature = send(&chain, &w[2], 0, 1, 1_000_000, gd);
        bad_signature.signature[7] ^= 1;
        let w2_first = send(&chain, &w[2], 0, 2, 1_000_000, gd);
        let mut other_chain = send(&chain, &w[3], 0, 1, 0, gd);
        other_chain.chain_id.0[0] ^= 1;
        sign(&w[3], &mut other_chain);
        let w1_second = send(&chain, &w[1], 1, 1, 0, gd);
        let pool = vec![
            w1_first.clone(),
            bad_signature,
            w2_first.clone(),
            send(&chain, &w[1], 3, 1, 0, gd), // a nonce gap
            w1_first.clone(),                 // the same transaction twice
            w1_second.clone(),
            send(&chain, &w[1], 1, 9, 0, gd), // a second nonce 1
            other_chain,                      // another chain's
            send(&chain, &w[3], 0, 1, 0, [0x51; 32].into()), // `recent` names no ancestor
            send(&chain, &w[4], 0, FUNDS, 0, gd), // an overspend
        ];

        let (store, built, parent) = build_on_genesis(store, &chain, &g, &pool).await;
        let built = built.unwrap();
        let block = Block::decode(&built).unwrap();
        assert_eq!(block.txs, [w2_first, w1_first, w1_second]);
        validity::check(&chain, &block, &parent).unwrap();
        assert_eq!(store.pending_blocks(), [(1, block.digest())]);

        let (store, again, _) = build_on_genesis(store, &chain, &g, &pool).await;
        assert_eq!(again.unwrap(), built);
        let (store, verdict) = store.deliver(&chain, &built).await.unwrap();
        assert!(verdict.is_ok());
        assert_eq!(store.published().tip().header.digest, block.digest());
    });
}

/// The builder stops at `MAX_TXS`, and at `BLOCK_MAX` when first sends fill the bytes first;
/// both blocks certify.
#[test]
fn builder_stops_at_block_limits() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(5);
        let chain = Chain::of(&g.encode()).unwrap();
        let gd = genesis_block(&created(&ctx, "probe", &g).await)
            .await
            .digest();
        let w0 = wallet(0);
        let plain: Vec<Transaction> = (0..=400).map(|n| send(&chain, &w0, n, 1, 0, gd)).collect();

        let store = created(&ctx, "count", &g).await;
        let (_, built, _) = build_on_genesis(store, &chain, &g, &plain).await;
        let block = Block::decode(&built.unwrap()).unwrap();
        assert_eq!(block.txs.len(), MAX_TXS);

        // Four more first sends (4,040 bytes each) ahead of wallet 0's run: the bytes run out
        // before the count does.
        let mut pool: Vec<Transaction> = (1..5)
            .map(|i| send(&chain, &wallet(i), 0, 1, 0, gd))
            .collect();
        pool.extend(plain);
        let store = created(&ctx, "bytes", &g).await;
        let (_, built, _) = build_on_genesis(store, &chain, &g, &pool).await;
        let built = built.unwrap();
        let block = Block::decode(&built).unwrap();
        assert!(block.txs.len() < MAX_TXS);
        assert!(built.len() <= BLOCK_MAX);
        assert!(built.len() + 4 + block.txs[block.txs.len() - 1].encoded_len() > BLOCK_MAX);
    });
}

/// A parent the store does not hold is `MissingAncestry`, and nothing is held.
#[test]
fn builder_needs_a_held_parent() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(1);
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let unknown = Digest::from([0x77; 32]);
        let ctx_bytes = context(1, &leader(&g, 1), &unknown);
        // The pool is not read for a block that cannot be built (Codex 4a round 1).
        let read = std::cell::Cell::new(0);
        let held = [send(&chain, &wallet(0), 0, 1, 0, unknown)];
        let counted = held.iter().inspect(|_| read.set(read.get() + 1));
        let (store, built) = store
            .build(&chain, &unknown, &ctx_bytes, 1_000_000, counted)
            .await
            .unwrap();
        assert!(matches!(built, Err(Reject::MissingAncestry { from: 1 })));
        assert!(store.pending_blocks().is_empty());
        assert_eq!(read.get(), 0);

        // A committed block below the tip is not held either.
        let genesis = genesis_block(&store).await.header;
        let b1 = child(&store, &chain, &g, &genesis, 1, Vec::new()).await;
        let (store, verdict) = store.deliver(&chain, &bytes(&b1)).await.unwrap();
        assert!(verdict.is_ok());
        let ctx_bytes = context(2, &leader(&g, 2), &genesis.digest());
        let at = genesis.timestamp_ms + 500;
        let (store, built) = store
            .build(&chain, &genesis.digest(), &ctx_bytes, at, &[])
            .await
            .unwrap();
        assert!(matches!(built, Err(Reject::MissingAncestry { from: 2 })));
        assert!(store.pending_blocks().is_empty());
    });
}

/// On a cached parent, the builder runs on the parent's staged state: a sender's next nonce
/// after the parent's transfer is included, and a `recent` past the window (genesis, over
/// 600,000 ms older) or naming a sibling is skipped (V2).
#[test]
fn builds_on_a_cached_parent() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(1);
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await.header;
        let w0 = wallet(0);
        let first = send(&chain, &w0, 0, 1, 0, genesis.digest());
        let b1 = child(&store, &chain, &g, &genesis, 1, vec![first]).await;
        let sibling = child(&store, &chain, &g, &genesis, 2, Vec::new()).await;
        let (store, verdict) = store.certify(&chain, &bytes(&b1), &[]).await.unwrap();
        assert!(verdict.is_ok());
        let (store, verdict) = store.certify(&chain, &bytes(&sibling), &[]).await.unwrap();
        assert!(verdict.is_ok());

        let next = send(&chain, &w0, 1, 1, 0, b1.digest());
        let pool = [
            send(&chain, &w0, 1, 2, 0, genesis.digest()),
            send(&chain, &w0, 1, 3, 0, sibling.digest()),
            next.clone(),
        ];
        let ctx_bytes = context(3, &leader(&g, 3), &b1.digest());
        let at = genesis.timestamp_ms + crate::ledger::validity::RECENT_MS + 1;
        let (store, built) = store
            .build(&chain, &b1.digest(), &ctx_bytes, at, &pool)
            .await
            .unwrap();
        let block = Block::decode(&built.unwrap()).unwrap();
        assert_eq!(block.txs, [next]);
        assert!(store.pending_blocks().contains(&(2, block.digest())));
    });
}

/// BP3: past K = 256 heights above the committed block, the leader's block is empty, whatever
/// its pool; at K it is not. After a restart, with the path certified again from ancestry, the
/// rule still counts from the committed height (decision 0038, D-2).
#[test]
fn empty_past_k() {
    deterministic::Runner::default().start(|ctx| async move {
        assert_eq!(EMPTY_PAST, 256);
        let g = genesis(1);
        let chain = Chain::of(&g.encode()).unwrap();
        let mut store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let pool = [transfer_from(&chain, genesis.digest())];
        let mut path: Vec<Block> = vec![genesis];
        for view in 1..=EMPTY_PAST {
            let parent = path[path.len() - 1].header;
            let b = child(&store, &chain, &g, &parent, view, Vec::new()).await;
            let (s, verdict) = store.certify(&chain, &bytes(&b), &[]).await.unwrap();
            assert!(verdict.is_ok());
            store = s;
            path.push(b);
        }
        let on = |store: TestStore, parent: &HeaderM1, view: u64| {
            let ctx_bytes = context(view, &leader(&g, view), &parent.digest());
            let (at, digest) = (parent.timestamp_ms + 250, parent.digest());
            let (chain, pool) = (&chain, &pool);
            async move {
                let (store, built) = store
                    .build(chain, &digest, &ctx_bytes, at, pool)
                    .await
                    .unwrap();
                (store, Block::decode(&built.unwrap()).unwrap())
            }
        };

        // Height K + 1: empty. Height K: the pool's transfer is included. (K + 1 first: the
        // block at K is a sibling of block 256, and the cache then keeps its path instead.)
        let (store, past_k) = on(store, &path[256].header, 1_001).await;
        assert_eq!(
            (past_k.header.height, past_k.txs.len()),
            (EMPTY_PAST + 1, 0)
        );
        let (store, at_k) = on(store, &path[255].header, 1_000).await;
        assert_eq!((at_k.header.height, at_k.txs.len()), (EMPTY_PAST, 1));

        drop(store);
        let store = TestStore::open(ctx.child("open"), &layout("node"))
            .await
            .unwrap();
        let ancestry: Vec<Vec<u8>> = path[1..256].iter().map(bytes).collect();
        let (store, verdict) = store
            .certify(&chain, &bytes(&path[256]), &ancestry)
            .await
            .unwrap();
        assert!(verdict.is_ok());
        let (store, again) = on(store, &path[256].header, 1_001).await;
        assert!(again.txs.is_empty());
        // Past K the pool is not read at all (Codex 4a round 1).
        let read = std::cell::Cell::new(0);
        let counted = pool.iter().inspect(|_| read.set(read.get() + 1));
        let parent = path[256].header;
        let ctx_bytes = context(1_001, &leader(&g, 1_001), &parent.digest());
        let (store, built) = store
            .build(
                &chain,
                &parent.digest(),
                &ctx_bytes,
                parent.timestamp_ms + 250,
                counted,
            )
            .await
            .unwrap();
        assert!(Block::decode(&built.unwrap()).unwrap().txs.is_empty());
        assert_eq!(read.get(), 0);

        // Once block 1 commits, the same height is K above the committed block, and the
        // transfer is included again (Codex 3c round 1).
        let (store, verdict) = store.deliver(&chain, &bytes(&path[1])).await.unwrap();
        assert!(verdict.is_ok());
        let (_, refilled) = on(store, &path[256].header, 1_001).await;
        assert_eq!(
            (refilled.header.height, refilled.txs.len()),
            (EMPTY_PAST + 1, 1)
        );
    });
}

/// Wallet 0's first send, naming `recent`.
fn transfer_from(chain: &Chain, recent: Digest) -> Transaction {
    send(chain, &wallet(0), 0, 1, 0, recent)
}

/// D-3 as amended (decision 0038): the leader's ledger runs once, while filling. The block is
/// certified through every other certification check and held, so certifying it again executes
/// nothing; another store certifies the same bytes, executing them once.
#[test]
fn build_executes_once() {
    deterministic::Runner::default().start(|ctx| async move {
        let g = genesis(3);
        let chain = Chain::of(&g.encode()).unwrap();
        let store = created(&ctx, "node", &g).await;
        let gd = genesis_block(&store).await.digest();
        let w: Vec<Wallet> = (0..3).map(wallet).collect();
        let pool: Vec<Transaction> = w.iter().map(|w| send(&chain, w, 0, 1, 0, gd)).collect();
        let before = store.executions();
        let (store, built, _) = build_on_genesis(store, &chain, &g, &pool).await;
        let built = built.unwrap();
        assert_eq!(store.executions() - before, 1, "one ledger run");
        assert_eq!(Block::decode(&built).unwrap().txs.len(), 3);
        let digest = Block::decode(&built).unwrap().digest();
        assert!(store.holds(1, &digest), "held as certified");
        let (store, again) = store.certify(&chain, &built, &[]).await.unwrap();
        assert_eq!(again.unwrap(), digest);
        assert_eq!(
            store.executions() - before,
            1,
            "the second certification is a cache hit"
        );
        let other = created(&ctx, "other", &g).await;
        let (other, verdict) = other.certify(&chain, &built, &[]).await.unwrap();
        assert_eq!(verdict.unwrap(), digest);
        assert_eq!(other.executions(), 1);
    });
}
