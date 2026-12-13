//! S4 catch-up in the coded runs (storage spec G5): each member executes every finalized block
//! marshal delivers through `kestrel_execution::store::Store::deliver`, then acknowledges it.
//!
//! A `PayBlock` carries no Kestrel header yet (the node wires real blocks in M1). A shared
//! reference executor, the `Oracle`, turns each finalized `PayBlock` into the Kestrel block a
//! proposer would have built: contents derived from the `PayBlock`, roots from the oracle's own
//! store. Each member's store executes that block on its own state and checks every root
//! (G1), so the members agree with the oracle only if execution is deterministic.

use std::collections::BTreeMap;
use std::sync::Arc;

use commonware_consensus::Heightable as _;
use commonware_cryptography::sha256::Digest as KDigest;
use commonware_cryptography::{Digested, Digestible as _, Hasher as _, Sha256};
use commonware_parallel::Sequential;
use commonware_runtime::{Spawner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::Acknowledgement as _;
use commonware_utils::acknowledgement::Exact;
use commonware_utils::sync::{AsyncMutex, AsyncRwLock, Mutex};
use futures::StreamExt as _;
use futures::channel::mpsc;
use kestrel_execution::history::History;
use kestrel_execution::state::{self, Changes, Key, Layout, Record, State, record_key};
use kestrel_execution::store::{self, Block, Published, Store};
use kestrel_protocol::header::Header;
use kestrel_protocol::receipts::{self, Receipt};
use kestrel_protocol::state::scheme1;

use crate::coded::block::PayBlock;
use crate::ledger::D;

pub type Translator = EightCap;
pub type Strategy = Sequential;
pub type ExecStore = Store<deterministic::Context, Translator, Strategy>;
/// A member's store as the node shares it: a commit takes it out of the slot and back (G2),
/// and readers (proof jobs, sync serving, Y6) borrow it under the read lock.
pub type Shared = Arc<AsyncRwLock<Option<ExecStore>>>;
/// A delivered block and marshal's acknowledgement, in delivery order.
pub type Delivery = (Digested<PayBlock>, Exact);

pub fn layout(prefix: String) -> Layout<EightCap, Sequential> {
    Layout {
        prefix,
        translator: EightCap,
        strategy: Sequential,
    }
}

pub fn h(label: &str, i: u64) -> [u8; 32] {
    Sha256::hash(&[label.as_bytes(), &i.to_be_bytes()]).0
}

/// The Kestrel contents a `PayBlock` stands for: two balance updates, and one receipt per
/// payment (at most four), each with the receipt's version byte (wallet-trust, Receipt) so the
/// wallet accepts proofs of it.
fn contents(pay: &PayBlock) -> (Changes, Vec<Receipt>) {
    let height = pay.height().get();
    let mut changes = Changes::new();
    changes.insert(acct(height % 8), Some(h("bal", pay.cumulative).to_vec()));
    changes.insert(acct(8 + height % 3), Some(h("fee", height).to_vec()));
    let receipts = (0..u64::from(pay.payments.min(4)))
        .map(|j| {
            let seed = h("receipt", height * 8 + j);
            core::array::from_fn(|k| if k == 0 { 0x01 } else { seed[k % 32] })
        })
        .collect();
    (changes, receipts)
}

/// A HeaderV1 prefix (wallet-trust): chain, height, epoch 0, the `PayBlock`'s time, parent,
/// the body's commitment as `tx_root` (`store::body_root`) and roots; the next committee is
/// zero.
fn header(
    height: u64,
    parent: &KDigest,
    time: u64,
    (changes, receipts): (&Changes, &[Receipt]),
    roots: [&KDigest; 3],
) -> Vec<u8> {
    let mut b = vec![0x01];
    b.extend_from_slice(&h("sim-chain", 0));
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&0u64.to_be_bytes());
    b.extend_from_slice(&time.to_be_bytes());
    b.extend_from_slice(&parent.0);
    b.extend_from_slice(&store::body_root(changes, receipts).0);
    for root in roots {
        b.extend_from_slice(&root.0);
    }
    b.extend_from_slice(&[0; 32]);
    b
}

/// Account `i`'s balance-leaf key (execution spec A2).
fn acct(i: u64) -> Key {
    record_key(Record::Balance, &Key::new(h("acct", i)))
}

/// The genesis block every member's store starts from.
async fn genesis(context: deterministic::Context) -> Block {
    let changes: Changes = (0..4)
        .map(|i| (acct(i), Some(h("bal", i).to_vec())))
        .collect();
    let l = layout("exec-genesis".into());
    let state = State::create(context.child("state"), &l, &changes)
        .await
        .expect("genesis state");
    let history = History::init(context.child("history"), &l.prefix, Sequential)
        .await
        .expect("genesis history");
    let empty = history.root().expect("empty history root");
    let roots = [&receipts::root(&[]), &scheme1(&state.root()), &empty];
    Block {
        header: header(0, &KDigest::from([0; 32]), 0, (&changes, &[]), roots),
        changes,
        receipts: Vec::new(),
    }
}

/// The reference executor: one store fed the finalized chain once, in height order.
pub struct Oracle {
    genesis: Block,
    inner: AsyncMutex<OracleInner>,
}

struct OracleInner {
    store: Option<ExecStore>,
    by_pay: BTreeMap<D, Block>,
    by_height: BTreeMap<u64, Header>,
}

impl Oracle {
    pub async fn new(context: deterministic::Context) -> Arc<Self> {
        let genesis = genesis(context.child("genesis")).await;
        let store = ExecStore::create_executed(
            context.child("store"),
            &layout("exec-oracle".into()),
            genesis.clone(),
        )
        .await
        .expect("oracle store");
        let tip = store.published().tip().header;
        Arc::new(Self {
            genesis,
            inner: AsyncMutex::new(OracleInner {
                store: Some(store),
                by_pay: BTreeMap::new(),
                by_height: BTreeMap::from([(0, tip)]),
            }),
        })
    }

    /// The Kestrel block for finalized `pay`, built on the oracle's tip the first time.
    async fn block(&self, pay: &Digested<PayBlock>) -> Block {
        // Marshal delivers the genesis block too.
        if pay.height().get() == 0 {
            return self.genesis.clone();
        }
        let mut inner = self.inner.lock().await;
        if let Some(block) = inner.by_pay.get(&pay.digest()) {
            return block.clone();
        }
        let store = inner.store.take().expect("oracle store");
        let tip = store.published().tip().header;
        assert_eq!(
            tip.height + 1,
            pay.height().get(),
            "finalized blocks out of order"
        );
        let (changes, receipts) = contents(pay.inner());
        let roots = store
            .propose(&tip.digest, &changes, &receipts)
            .await
            .expect("propose")
            .expect("proposal roots");
        let roots = [&roots.receipts_root, &roots.state_root, &roots.history_root];
        let block = Block {
            header: header(
                tip.height + 1,
                &tip.digest,
                pay.inner().timestamp,
                (&changes, &receipts),
                roots,
            ),
            changes,
            receipts,
        };
        let (store, verdict) = store.deliver(block.clone()).await.expect("oracle deliver");
        verdict.expect("oracle block refused");
        let tip = store.published().tip().header;
        inner.store = Some(store);
        inner.by_pay.insert(pay.digest(), block.clone());
        inner.by_height.insert(tip.height, tip);
        block
    }

    /// The oracle's header at `height`, once executed.
    pub async fn header_at(&self, height: u64) -> Option<Header> {
        self.inner.lock().await.by_height.get(&height).copied()
    }

    pub async fn height(&self) -> u64 {
        self.inner
            .lock()
            .await
            .by_height
            .keys()
            .next_back()
            .copied()
            .unwrap_or(0)
    }
}

/// One member's view of its executor, shared with the test across restarts.
#[derive(Clone, Default)]
pub struct Member {
    /// The member's published tip, once its store is open.
    pub published: Arc<Mutex<Option<Published>>>,
    /// The member's store, shared as the node shares it.
    pub store: Shared,
    /// Withhold the acknowledgement of this height, after committing it (crash before ack).
    pub hold: Arc<Mutex<Option<u64>>>,
    pub held: Arc<Mutex<bool>>,
    /// Blocks delivered again at or below the committed height (G5's idempotence).
    pub redelivered: Arc<Mutex<usize>>,
}

impl Member {
    pub fn tip(&self) -> Option<Header> {
        self.published.lock().as_ref().map(|p| p.tip().header)
    }
}

/// Starts member `node`'s executor under `context`: opens its store (creating it from genesis
/// on first start), then delivers each finalized block to it before acknowledging marshal.
pub fn spawn(
    context: deterministic::Context,
    node: usize,
    oracle: Arc<Oracle>,
    member: Member,
) -> mpsc::UnboundedSender<Delivery> {
    let (tx, mut rx) = mpsc::unbounded::<Delivery>();
    context.spawn(move |context| async move {
        let l = layout(format!("exec-{node}"));
        // A killed instance's store goes first: the restart opens its own.
        drop(member.store.write().await.take());
        let store = match ExecStore::open(context.child("open"), &l).await {
            Ok(store) => store,
            Err(store::Error::State(state::Error::ConfigIdMissing)) => {
                ExecStore::create_executed(context.child("create"), &l, oracle.genesis.clone())
                    .await
                    .expect("create the member's store")
            }
            Err(e) => unreachable!("member {node} cannot open its store: {e}"),
        };
        *member.published.lock() = Some(store.published());
        let published = store.published();
        *member.store.write().await = Some(store);
        while let Some((pay, ack)) = rx.next().await {
            let block = oracle.block(&pay).await;
            if pay.height().get() <= published.tip().header.height {
                *member.redelivered.lock() += 1;
            }
            {
                let mut slot = member.store.write().await;
                let store = slot.take().expect("the member's store");
                let (next, verdict) = store.deliver(block).await.expect("deliver");
                verdict.expect("a finalized block was refused");
                *slot = Some(next);
            }
            if *member.hold.lock() == Some(pay.height().get()) {
                *member.held.lock() = true;
                futures::future::pending::<()>().await;
            }
            ack.acknowledge();
        }
    });
    tx
}
