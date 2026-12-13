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
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::Acknowledgement as _;
use commonware_utils::acknowledgement::Exact;
use commonware_utils::sync::{AsyncMutex, AsyncRwLock, Mutex};
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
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

/// A HeaderV1 prefix (wallet-trust): chain, height, epoch 0, the `PayBlock`'s time, parent, a
/// `tx_root` fixed per height (executed blocks are trusted as given, D-3) and roots; the next
/// committee is zero.
fn header(height: u64, parent: &KDigest, time: u64, roots: [&KDigest; 3]) -> Vec<u8> {
    let mut b = vec![0x01];
    b.extend_from_slice(&h("sim-chain", 0));
    b.extend_from_slice(&height.to_be_bytes());
    b.extend_from_slice(&0u64.to_be_bytes());
    b.extend_from_slice(&time.to_be_bytes());
    b.extend_from_slice(&parent.0);
    b.extend_from_slice(&h("sim-tx", height));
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
        header: header(0, &KDigest::from([0; 32]), 0, roots),
        changes,
        receipts: Vec::new(),
    }
}

/// The reference executor and builder: the Kestrel block of any `PayBlock`, finalized or not,
/// built once on its parent's with the oracle's own store, which certifies every block it
/// builds (G1) and commits the finalized chain once, in height order. It costs no simulated
/// time. One task on the run's own context, never killed or cancelled, does all of the
/// store's work (`requests`), so no caller that is aborted can leave the store taken out.
pub struct Oracle {
    genesis: Block,
    inner: AsyncMutex<OracleInner>,
    requests: mpsc::UnboundedSender<OracleRequest>,
}

enum OracleRequest {
    Blocks(Vec<Digested<PayBlock>>, oneshot::Sender<Option<Vec<Block>>>),
    Finalized(Digested<PayBlock>, oneshot::Sender<Block>),
}

struct OracleInner {
    store: Option<ExecStore>,
    by_pay: BTreeMap<D, Block>,
    /// Every built block by its Kestrel digest, for the ancestry a certification needs.
    by_digest: BTreeMap<KDigest, Block>,
    by_height: BTreeMap<u64, Header>,
}

fn parsed(block: &Block) -> Header {
    Header::decode(&block.header).expect("a built header")
}

impl OracleInner {
    /// The block for `pay` on `parent`, built and certified on the oracle's store the first
    /// time; `None` when `parent` is off the oracle's finalized chain (G1's `ForeignBranch`).
    async fn build(&mut self, parent: &Block, pay: &Digested<PayBlock>) -> Option<Block> {
        if let Some(block) = self.by_pay.get(&pay.digest()) {
            return Some(block.clone());
        }
        let mut store = self.store.take().expect("oracle store");
        let parent = parsed(parent);
        let (changes, receipts) = contents(pay.inner());
        let roots = loop {
            match store.propose(&parent.digest, &changes, &receipts).await {
                Ok(Ok(roots)) => break roots,
                // Evicted from the oracle's cache: certify it again from its ancestry.
                Ok(Err(store::Reject::MissingAncestry { .. })) => {
                    match self.recertify(store, parent.digest).await {
                        (again, true) => store = again,
                        (again, false) => {
                            self.store = Some(again);
                            return None;
                        }
                    }
                }
                other => unreachable!("oracle proposal on {}: {other:?}", parent.height),
            }
        };
        let roots = [&roots.receipts_root, &roots.state_root, &roots.history_root];
        let time = pay.inner().timestamp;
        let block = Block {
            header: header(parent.height + 1, &parent.digest, time, roots),
            changes,
            receipts,
        };
        let (store, verdict) = store
            .certify_executed(block.clone(), Vec::new())
            .await
            .expect("oracle certify");
        verdict.expect("oracle block refused");
        self.store = Some(store);
        self.by_pay.insert(pay.digest(), block.clone());
        self.by_digest.insert(parsed(&block).digest, block.clone());
        Some(block)
    }

    /// Certifies the built block `digest` again on `store`, with every built block between it
    /// and the oracle's committed tip as ancestry; false when it does not descend from the tip.
    async fn recertify(&self, store: ExecStore, digest: KDigest) -> (ExecStore, bool) {
        let tip = store.published().tip().header;
        let block = self.by_digest.get(&digest).expect("a built block").clone();
        let mut ancestry = Vec::new();
        let mut at = parsed(&block);
        while at.parent != tip.digest {
            if at.height <= tip.height + 1 {
                return (store, false);
            }
            let ancestor = self.by_digest.get(&at.parent).expect("a built ancestor");
            at = parsed(ancestor);
            ancestry.push(ancestor.clone());
        }
        ancestry.reverse();
        let (store, verdict) = store
            .certify_executed(block, ancestry)
            .await
            .expect("oracle certify again");
        verdict.expect("oracle block refused again");
        (store, true)
    }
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
        let (requests, mut rx) = mpsc::unbounded();
        let oracle = Arc::new(Self {
            genesis: genesis.clone(),
            inner: AsyncMutex::new(OracleInner {
                store: Some(store),
                by_pay: BTreeMap::new(),
                by_digest: BTreeMap::from([(tip.digest, genesis)]),
                by_height: BTreeMap::from([(0, tip)]),
            }),
            requests,
        });
        let actor = oracle.clone();
        context.child("actor").spawn(move |_| async move {
            while let Some(request) = rx.next().await {
                match request {
                    OracleRequest::Blocks(chain, reply) => {
                        let _ = reply.send(actor.build_chain(&chain).await);
                    }
                    OracleRequest::Finalized(pay, reply) => {
                        let _ = reply.send(actor.commit_finalized(&pay).await);
                    }
                }
            }
        });
        oracle
    }

    /// The Kestrel blocks of `chain`, oldest first, each `PayBlock` the parent of the next.
    /// The first is genesis's or its parent's block is built; the rest are built as needed.
    /// `None` when the chain is off the oracle's finalized chain.
    pub async fn blocks(&self, chain: &[Digested<PayBlock>]) -> Option<Vec<Block>> {
        let (reply, answer) = oneshot::channel();
        let request = OracleRequest::Blocks(chain.to_vec(), reply);
        self.requests
            .unbounded_send(request)
            .expect("oracle running");
        answer.await.expect("oracle answers")
    }

    /// The Kestrel block for finalized `pay`, committed on the oracle's store the first time.
    async fn block(&self, pay: &Digested<PayBlock>) -> Block {
        let (reply, answer) = oneshot::channel();
        let request = OracleRequest::Finalized(pay.clone(), reply);
        self.requests
            .unbounded_send(request)
            .expect("oracle running");
        answer.await.expect("oracle answers")
    }

    /// [`Oracle::blocks`], on the actor.
    async fn build_chain(&self, chain: &[Digested<PayBlock>]) -> Option<Vec<Block>> {
        let mut inner = self.inner.lock().await;
        let mut out: Vec<Block> = Vec::with_capacity(chain.len());
        for pay in chain {
            if pay.height().get() == 0 {
                out.push(self.genesis.clone());
                continue;
            }
            let parent = match out.last() {
                Some(parent) => parent.clone(),
                None => inner
                    .by_pay
                    .get(&pay.inner().parent)
                    .cloned()
                    .or_else(|| (pay.height().get() == 1).then(|| self.genesis.clone()))
                    .expect("a chain starts on a built block"),
            };
            out.push(inner.build(&parent, pay).await?);
        }
        Some(out)
    }

    /// The height of the highest block the oracle has built, finalized or not.
    pub async fn highest_built(&self) -> u64 {
        let inner = self.inner.lock().await;
        inner
            .by_pay
            .values()
            .map(|b| parsed(b).height)
            .max()
            .unwrap_or(0)
    }

    /// The block `PayBlock` `pay` stands for, as a block the oracle has built.
    pub async fn built(&self, pay: &D) -> Option<Block> {
        self.inner.lock().await.by_pay.get(pay).cloned()
    }

    /// [`Oracle::block`], on the actor.
    async fn commit_finalized(&self, pay: &Digested<PayBlock>) -> Block {
        // Marshal delivers the genesis block too.
        if pay.height().get() == 0 {
            return self.genesis.clone();
        }
        let block = self
            .build_chain(std::slice::from_ref(pay))
            .await
            .expect("a finalized block is on the finalized chain")
            .remove(0);
        let mut inner = self.inner.lock().await;
        let store = inner.store.take().expect("oracle store");
        let tip = store.published().tip().header;
        let height = pay.height().get();
        if height <= tip.height {
            inner.store = Some(store);
            return block;
        }
        assert_eq!(tip.height + 1, height, "finalized blocks out of order");
        let (store, verdict) = store
            .deliver_executed(block.clone())
            .await
            .expect("oracle deliver");
        verdict.expect("oracle block refused");
        let tip = store.published().tip().header;
        inner.store = Some(store);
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

/// The blocks a certification of `chain`'s last block executes on `store` (G1): none if that
/// block is held, otherwise it and every block of `chain` above the newest one held. `chain` is
/// oldest first, each block the parent of the next, the first on the committed tip or a held
/// block. Read through the store's public API alone: `propose` on a held block (cached, or the
/// committed tip) is `Ok`, and writes nothing.
pub async fn charge(store: &ExecStore, chain: &[Block]) -> usize {
    for (i, block) in chain.iter().enumerate().rev() {
        let digest = kestrel_protocol::header::block_digest(&block.header);
        let held = store
            .propose(&digest, &Changes::new(), &[])
            .await
            .expect("propose")
            .is_ok();
        if held {
            return chain.len() - 1 - i;
        }
    }
    chain.len()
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
    /// Every certification the member's store refused (`certify.rs`).
    pub refusals: Arc<Mutex<Vec<store::Reject>>>,
}

impl Member {
    pub fn tip(&self) -> Option<Header> {
        self.published.lock().as_ref().map(|p| p.tip().header)
    }

    pub fn refused(&self, reject: store::Reject) {
        self.refusals.lock().push(reject);
    }
}

/// Starts member `node`'s executor under `context`: opens its store (creating it from genesis
/// on first start), then delivers each finalized block to it before acknowledging marshal.
pub fn spawn(
    context: deterministic::Context,
    node: usize,
    oracle: Arc<Oracle>,
    member: Member,
    cost: Option<std::time::Duration>,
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
                // A block certified on this store commits from its cache; any other executes.
                let fresh = pay.height().get() > published.tip().header.height;
                let executed = match cost {
                    Some(_) if fresh => charge(&store, std::slice::from_ref(&block)).await,
                    _ => 0,
                };
                let (next, verdict) = store.deliver_executed(block).await.expect("deliver");
                verdict.expect("a finalized block was refused");
                *slot = Some(next);
                if let Some(cost) = cost {
                    context.sleep(cost * executed as u32).await;
                }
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

#[cfg(test)]
#[path = "exec_tests.rs"]
mod tests;
