//! The client channels end to end on a simulated ingress network: a transaction frame reaches
//! the pool, a proof request is answered with a bundle the wallet accepts, the answers awaited
//! stay bounded, and a failed store stops the node.

use super::*;
use crate::channels::{PROOFS, TRANSACTIONS, quota};
use crate::pool::Admission as Pool;
use crate::start::{self, Running, start};
use commonware_p2p::simulated::{self, Link, Oracle};
use commonware_runtime::{Runner as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::sync::AsyncMutex;
use commonware_utils::{NZUsize, Probability};
use kestrel_consensus::finalization::finalized_block;
use kestrel_crypto::address::Address;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN};
use kestrel_crypto::context::{CompositeContext, CompositeRole};
use kestrel_crypto::slh::{SlhPurpose, SlhSigningKey};
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::state::Key;
use kestrel_execution::store::testing::{TestStore, finalization as naming, layout};
use kestrel_execution::store::testing_chain::genesis;
use kestrel_protocol::tx::{Transaction, Transfer};
use kestrel_wallet::frame::{self, AnchorRef, Answer, Outstanding, Query, Status};
use std::sync::Arc;

type Ctx = deterministic::Context;
type Sim = (
    simulated::Sender<ValidatorKey, Ctx>,
    simulated::Receiver<ValidatorKey>,
);

fn key(seed: u8, purpose: CompositePurpose) -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(&[seed; 64], purpose).unwrap()
}

/// The node's key, and `clients` client keys.
fn peers(clients: u8) -> (ValidatorKey, Vec<ValidatorKey>) {
    let node = key(1, CompositePurpose::ValidatorConsensus)
        .public_key()
        .into();
    let clients = (0..clients)
        .map(|i| {
            key(0x60 + i, CompositePurpose::ValidatorConsensus)
                .public_key()
                .into()
        })
        .collect();
    (node, clients)
}

/// A provisioned node, started as a non-voter, its admission, and an ingress network between
/// it and `clients` clients (10 ms links).
struct Node {
    running: Running<Ctx, EightCap, commonware_parallel::Sequential>,
    admission: Admission<Ctx, ValidatorKey>,
    oracle: Oracle<ValidatorKey, Ctx>,
    me: ValidatorKey,
    clients: Vec<ValidatorKey>,
}

async fn node(ctx: &Ctx, clients: u8) -> Node {
    let g = genesis(4, 1);
    TestStore::create(ctx.child("create"), &layout("node"), &g.encode())
        .await
        .unwrap();
    let running = start(
        ctx.child("node"),
        start::Config {
            layout: layout("node"),
            genesis: g.encode(),
            votes: false,
            charge: None,
            begin: start::Begin::Genesis,
        },
    )
    .await
    .unwrap();
    let params = *Chain::of(&g.encode()).unwrap().params();
    let admission = Arc::new(AsyncMutex::new(Pool::new(ctx.child("admission"), params)));
    let (me, clients) = peers(clients);
    let (network, oracle) = simulated::Network::new_with_split_peers(
        ctx.child("ingress"),
        simulated::Config {
            max_size: 1024 * 1024,
            max_peers_per_set: NZUsize!(1 + clients.len()),
            disconnect_on_block: true,
            tracked_peer_sets: NZUsize!(1),
        },
        [me.clone()],
        clients.iter().cloned(),
    )
    .await;
    network.start();
    let link = Link {
        latency: Duration::from_millis(10),
        jitter: Duration::ZERO,
        success_rate: Probability::new(1, 1).unwrap(),
    };
    for client in &clients {
        oracle
            .add_link(me.clone(), client.clone(), link.clone())
            .await
            .unwrap();
        oracle
            .add_link(client.clone(), me.clone(), link.clone())
            .await
            .unwrap();
    }
    Node {
        running,
        admission,
        oracle,
        me,
        clients,
    }
}

async fn register(
    oracle: &Oracle<ValidatorKey, Ctx>,
    peer: &ValidatorKey,
) -> Clients<simulated::Sender<ValidatorKey, Ctx>, simulated::Receiver<ValidatorKey>> {
    let control = oracle.control(peer.clone());
    let channel = async |id| -> Sim { control.register(id, quota(id)).await.unwrap() };
    Clients {
        transactions: channel(TRANSACTIONS).await,
        proofs: channel(PROOFS).await,
    }
}

/// Serves `node`'s client channels, with marshal's finalization for every height naming the
/// published tip (the store stays at genesis here).
async fn serving(ctx: &Ctx, node: &Node) -> commonware_runtime::Handle<Stop> {
    serving_stalled(ctx, node, false).await
}

/// As [`serving`]; with `stall`, marshal's first lookup never returns.
async fn serving_stalled(ctx: &Ctx, node: &Node, stall: bool) -> commonware_runtime::Handle<Stop> {
    let channels = register(&node.oracle, &node.me).await;
    let store = node.running.store.clone();
    let admission = node.admission.clone();
    let tip = store.published().tip().header.digest;
    let lookups = Arc::new(std::sync::atomic::AtomicUsize::new(0));
    ctx.child("clients").spawn(move |context| async move {
        let limits = Limits::compute(&peers(0).0);
        let finalization = move |_| {
            let first = lookups.fetch_add(1, std::sync::atomic::Ordering::Relaxed) == 0;
            async move {
                if stall && first {
                    futures::future::pending::<()>().await;
                }
                Some(naming(&tip))
            }
        };
        serve(context, store, admission, channels, &limits, finalization).await
    })
}

/// A state request for the genesis account with stored keys, naming no anchor.
fn state_request(id: u32) -> Vec<u8> {
    let chain = Chain::of(&genesis(4, 1).encode()).unwrap();
    let account = transfer(&chain, 0, [0; 32].into()).sender;
    frame::Request {
        id,
        held: frame::Digest::from([0; 32]),
        query: Query::State {
            account: Key::new(*account.hash()),
        },
    }
    .encode()
}

/// The genesis account with stored keys (`testing_chain::genesis`), and a signed transfer of
/// its at `nonce` naming `recent`.
pub(crate) fn transfer(
    chain: &Chain,
    nonce: u64,
    recent: commonware_cryptography::sha256::Digest,
) -> Transaction {
    let spending = key(7, CompositePurpose::AccountSpending);
    let recovery = SlhSigningKey::from_seed(&[9; 48], SlhPurpose::AccountRecovery).public_key();
    let mut t = Transaction {
        chain_id: chain.params().chain_id,
        sender: Address::wallet_account(&spending.public_key(), &recovery),
        nonce,
        recent,
        max_fee_per_byte: chain.params().fee_per_byte,
        tip: 0,
        keys: None,
        transfer: Transfer {
            recipient: Address::from_hash([0x44; 32]),
            amount: 1,
            reference: 0,
        },
        signature: [0; SIGNATURE_LEN],
    };
    let context = CompositeContext::new(CompositeRole::Tx, &t.chain_id);
    t.signature = spending.sign(&context, &t.message()).unwrap();
    t
}

/// T1–T3 on the channel: a client's transfer, sent as a frame, is checked under the budget and
/// becomes a candidate for the leader's builder.
#[test]
fn transaction_frame_reaches_the_pool() {
    deterministic::Runner::default().start(|ctx| async move {
        let node = node(&ctx, 1).await;
        let _serving = serving(&ctx, &node).await;
        let mut client = register(&node.oracle, &node.clients[0]).await;
        let chain = Chain::of(&genesis(4, 1).encode()).unwrap();
        let recent = node.running.store.published().tip().header.digest;
        let tx = transfer(&chain, 0, recent);
        let sent = client
            .transactions
            .0
            .send(Recipients::One(node.me.clone()), tx.encode(), false);
        assert_eq!(sent, vec![node.me.clone()]);
        ctx.sleep(Duration::from_millis(100)).await;
        let pooled: Vec<_> = node
            .admission
            .lock()
            .await
            .candidates()
            .iter()
            .map(|t| t.id())
            .collect();
        assert_eq!(pooled, vec![tx.id()]);
    });
}

/// P1 and S1 over the channel: a state request is answered with a proof the wallet's own
/// decoder and verifier accept, and a bundle whose finalization names its header (storage P5).
#[test]
fn proof_round_trip_on_the_channel() {
    deterministic::Runner::default().start(|ctx| async move {
        let node = node(&ctx, 1).await;
        let _serving = serving(&ctx, &node).await;
        let mut client = register(&node.oracle, &node.clients[0]).await;
        let account = transfer(
            &Chain::of(&genesis(4, 1).encode()).unwrap(),
            0,
            [0; 32].into(),
        )
        .sender;
        let mut wallet = Outstanding::default();
        let request = frame::Request {
            id: 3,
            held: frame::Digest::from([0; 32]),
            query: Query::State {
                account: Key::new(*account.hash()),
            },
        };
        let bytes = wallet.send(node.me.clone(), request).unwrap();
        client
            .proofs
            .0
            .send(Recipients::One(node.me.clone()), bytes, false);
        let (from, reply) = client.proofs.1.recv().await.unwrap();
        assert_eq!(from, node.me);
        let frame::Received::Answered(_, Ok(Answer::State { proof, anchor })) =
            wallet.receive(&from, reply.as_ref())
        else {
            unreachable!("the wallet takes the reply")
        };
        let AnchorRef::Sent(bundle) = anchor else {
            unreachable!("a bundle: the request named no anchor")
        };
        let header = kestrel_protocol::header::Header::decode(&bundle.header).unwrap();
        assert_eq!(finalized_block(&bundle.finalization), Some(header.digest));
        assert!(
            proof
                .verify(&header.state_root, &Key::new(*account.hash()))
                .unwrap()
                .is_some()
        );
    });
}

/// P3 and the awaited answers' bound: while the store is held by a writer, the two builders
/// and the queue take 66 requests and the rest are answered `busy` at once. Once it is
/// released, the 66 answers come out together, and each client's quota (16 a second, burst 1)
/// lets one through at once: CW's sender drops the rest, as CW's resolver accepts.
#[test]
fn answers_in_flight_bounded() {
    deterministic::Runner::default().start(|ctx| async move {
        let node = node(&ctx, 4).await;
        let _serving = serving(&ctx, &node).await;
        let mut clients = Vec::new();
        for peer in &node.clients {
            clients.push(register(&node.oracle, peer).await);
        }
        let shared = node.running.store.shared();
        let held = shared.write().await;
        let accepted = proofs::QUEUE + proofs::BUILDERS;
        let total = accepted + 4;
        let request = |id: u32| {
            frame::Request {
                id,
                held: frame::Digest::from([0; 32]),
                query: Query::Receipt {
                    height: 0,
                    index: 0,
                },
            }
            .encode()
        };
        // 4 clients at 16 a second each stay within their quota.
        for id in 0..total {
            let client = &mut clients[id % 4];
            let sent =
                client
                    .proofs
                    .0
                    .send(Recipients::One(node.me.clone()), request(id as u32), false);
            assert_eq!(sent.len(), 1, "request {id}");
            if id % 4 == 3 {
                ctx.sleep(Duration::from_millis(63)).await;
            }
        }
        ctx.sleep(Duration::from_millis(100)).await;
        let mut busy = 0;
        for client in &mut clients {
            while let Some(Ok((_, reply))) = client.proofs.1.recv().now_or_never() {
                let reply = frame::Reply::decode(reply.as_ref(), frame::Kind::Receipt).unwrap();
                assert_eq!(reply.status, Status::Busy);
                busy += 1;
            }
        }
        assert_eq!(busy, total - accepted);
        drop(held);
        ctx.sleep(Duration::from_millis(1_500)).await;
        let mut answered = 0;
        for client in &mut clients {
            while let Some(Ok(_)) = client.proofs.1.recv().now_or_never() {
                answered += 1;
            }
        }
        assert_eq!(answered, 4);
    });
}

/// A store gone after a failed commit stops the node at the next transaction frame, rather
/// than admitting against nothing.
#[test]
fn client_tasks_stop_on_store_failure() {
    deterministic::Runner::default().start(|ctx| async move {
        let node = node(&ctx, 1).await;
        let serving = serving(&ctx, &node).await;
        let mut client = register(&node.oracle, &node.clients[0]).await;
        let chain = Chain::of(&genesis(4, 1).encode()).unwrap();
        let recent = node.running.store.published().tip().header.digest;
        let shared = node.running.store.shared();
        let taken = shared.write().await.take();
        assert!(taken.is_some());
        let tx = transfer(&chain, 0, recent);
        client
            .transactions
            .0
            .send(Recipients::One(node.me.clone()), tx.encode(), false);
        let stop = serving.await.unwrap();
        assert!(
            matches!(&stop, Stop::Fatal(Fatal(why)) if why.contains("the store is gone")),
            "{stop}"
        );
    });
}

/// Codex 7a round 2: a reply's frame is assembled inside the bounded set of awaited answers, so
/// a marshal lookup that never returns holds back no other client's reply.
#[test]
fn slow_lookup_holds_back_no_other_client() {
    deterministic::Runner::default().start(|ctx| async move {
        let node = node(&ctx, 2).await;
        let _serving = serving_stalled(&ctx, &node, true).await;
        let mut a = register(&node.oracle, &node.clients[0]).await;
        let mut b = register(&node.oracle, &node.clients[1]).await;
        a.proofs
            .0
            .send(Recipients::One(node.me.clone()), state_request(1), false);
        ctx.sleep(Duration::from_millis(50)).await;
        b.proofs
            .0
            .send(Recipients::One(node.me.clone()), state_request(2), false);
        let (_, reply) = b.proofs.1.recv().await.unwrap();
        let reply = frame::Reply::decode(reply.as_ref(), frame::Kind::State).unwrap();
        assert_eq!(reply.id, 2);
        assert!(matches!(
            reply.status,
            Status::Proof {
                bundle: Some(_),
                ..
            }
        ));
        ctx.sleep(Duration::from_secs(1)).await;
        assert!(a.proofs.1.recv().now_or_never().is_none());
    });
}
