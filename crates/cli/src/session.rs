//! One wallet command's conversation with the nodes (wallet-trust P1, B2, E4, S1, H1): requests
//! on the proof channel, each reply matched to its request (`frame::Outstanding`) and checked
//! before anything is used. A node is never trusted (A1): one whose data fails a check is not
//! asked again in this command, and when every node has failed, nothing is shown as verified.

use std::collections::BTreeSet;
use std::time::{Duration, Instant};

use commonware_cryptography::sha256::Digest;
use commonware_p2p::{CheckedSender as _, LimitedSender as _, Receiver as _, Recipients};
use commonware_runtime::{Clock as _, tokio};
use futures::future::{self, Either};
use kestrel_consensus::handshake::{HandshakeSigner, set_process_chain};
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::address::Address;
use kestrel_execution::ledger::records::BalanceLeaf;
use kestrel_execution::state::Key;
use kestrel_node::channels::Limits;
use kestrel_node::net::{self, Channel, ClientNetwork};
use kestrel_protocol::header::Header;
use kestrel_wallet::anchor::{Anchor, Pins, Reject};
use kestrel_wallet::budget::{Budget, Exceeded, NODES_MAX};
use kestrel_wallet::frame::{AnchorRef, Answer, Bundle, Outstanding, Query, Received, Request};
use kestrel_wallet::proof::{ReceiptProof, StateProof, Verified};

use crate::chain::Chain;

/// A request unanswered this long is sent again under a new `id` (a node's link may still be
/// coming up); the old one stays outstanding until the request ends.
const RESEND: Duration = Duration::from_millis(250);

/// Why a command stops.
#[derive(Debug)]
pub enum Stop {
    /// B2: a budget ran out.
    Budget(Exceeded),
    /// C5: a verified second digest at the anchor's height.
    Alarm,
    /// P1: every node failed; each failure, in order, by node.
    AllFailed(Vec<Failure>),
    Other(String),
}

/// One node's failed attempt.
#[derive(Clone, Debug)]
pub struct Failure {
    pub node: String,
    pub why: String,
    /// Its data failed verification (not merely busy, behind or silent).
    pub bad_data: bool,
}

/// A verified account state: the anchor it rests on, that anchor's finalization if the anchor
/// is new (to commit, W2), and the account's balance leaf (`None`: no account yet, S1).
pub struct State {
    pub anchor: Anchor,
    pub finalization: Option<Vec<u8>>,
    pub leaf: Option<BalanceLeaf>,
}

/// A verified receipt and the block anchor it rests on (H1 kind 0).
pub struct Found {
    pub verified: Verified,
    pub proof: ReceiptProof,
    pub anchor: Anchor,
    pub finalization: Vec<u8>,
    pub leaf_count: u32,
}

/// What a receipt request found.
pub enum Lookup {
    Found(Box<Found>),
    /// A node holds the block and has no receipt at that index (an empty block, or past its
    /// last receipt). Not trusted: at worst a payment is reported unconfirmed (H3, P3).
    Absent,
    /// No node could serve it yet.
    NotYet,
}

/// What became of one request.
enum Reply {
    /// No answer within the wait.
    Silent,
    Answer(Answer),
    /// A reply that answers the request but fails the frame checks.
    Rejected(String),
}

enum Attempt<T> {
    Ok(T),
    /// The node is behind, busy or silent: skipped for this request only.
    Skip(String),
    /// The node's data failed a check: never asked again in this command (P1).
    Bad(String),
}

pub struct Session {
    context: tokio::Context,
    pins: Pins,
    nodes: Vec<ValidatorKey>,
    /// Nodes whose data failed a check (P1).
    bad: BTreeSet<usize>,
    failures: Vec<Failure>,
    transactions: Channel<tokio::Context>,
    proofs: commonware_p2p::authenticated::lookup::Sender<ValidatorKey, tokio::Context>,
    replies: commonware_p2p::authenticated::lookup::Receiver<ValidatorKey>,
    outstanding: Outstanding<ValidatorKey>,
    next_id: u32,
    budget: Budget,
    started: Instant,
    /// Composite verifications one finalization may cost: the committee's size (B2).
    committee: u64,
    cursor: usize,
    _network: (net::Oracle, commonware_runtime::Handle<()>),
}

impl Session {
    /// Starts the command's ingress network to the chain's nodes, at most [`NODES_MAX`] (B2).
    pub fn connect(context: tokio::Context, chain: &mut Chain) -> Result<Self, String> {
        let chain_id = *chain.pins.chain_id();
        // The process-wide chain the handshake binds; a second set within one process is the
        // same chain, refused only if it differs.
        let _ = set_process_chain(chain_id);
        let client = chain
            .client
            .take()
            .ok_or_else(|| "The devnet's client key is in use.".to_string())?;
        let me: ValidatorKey = client.public_key().into();
        let signer =
            HandshakeSigner::new(client).map_err(|e| format!("The devnet's client key: {e:?}."))?;
        let nodes: Vec<_> = chain.nodes.iter().take(NODES_MAX).cloned().collect();
        let limits = Limits::compute(&me);
        let ClientNetwork {
            transactions,
            proofs,
            oracle,
            handle,
        } = net::client(&context, signer, &chain_id, &limits, &nodes, chain.public)
            .map_err(|e| format!("Cannot start the network: {e}."))?;
        Ok(Self {
            context,
            pins: chain.pins.clone(),
            committee: chain.pins.committee_size() as u64,
            nodes: nodes.into_iter().map(|(k, _)| k).collect(),
            bad: BTreeSet::new(),
            failures: Vec::new(),
            transactions,
            proofs: proofs.0,
            replies: proofs.1,
            outstanding: Outstanding::default(),
            next_id: 0,
            budget: Budget::new(0),
            started: Instant::now(),
            cursor: 0,
            _network: (oracle, handle),
        })
    }

    fn elapsed_ms(&self) -> u64 {
        u64::try_from(self.started.elapsed().as_millis()).unwrap_or(u64::MAX)
    }

    pub fn name(&self, node: usize) -> String {
        format!("node {node}")
    }

    /// The nodes not yet failed, starting after the last one used, so requests spread.
    fn order(&mut self) -> Vec<usize> {
        let n = self.nodes.len();
        let start = self.cursor;
        self.cursor = (self.cursor + 1) % n.max(1);
        (0..n)
            .map(|i| (start + i) % n)
            .filter(|i| !self.bad.contains(i))
            .collect()
    }

    fn fail(&mut self, node: usize, why: String, bad_data: bool) {
        if bad_data {
            self.bad.insert(node);
        }
        self.failures.push(Failure {
            node: self.name(node),
            why,
            bad_data,
        });
    }

    fn all_failed(&mut self) -> Stop {
        Stop::AllFailed(std::mem::take(&mut self.failures))
    }

    /// Sends `query` to `node` and waits for its answer: resent under a new `id` every
    /// [`RESEND`] until `wait` (at most B2's per-request 10 s) runs out. Every frame received
    /// is charged to the budget before it is read.
    async fn ask(
        &mut self,
        node: usize,
        query: Query,
        held: Digest,
        wait: Duration,
    ) -> Result<Reply, Stop> {
        let key = self.nodes[node].clone();
        let limit = self
            .budget
            .request_timeout(self.elapsed_ms())
            .map_err(Stop::Budget)?;
        let wait = wait.min(Duration::from_millis(limit));
        let deadline = Instant::now() + wait;
        let mut ids = Vec::new();
        let mut next_send = Instant::now();
        let result = loop {
            let now = Instant::now();
            if now >= deadline {
                break None;
            }
            if now >= next_send {
                // Within the channel's per-node rate (network table), or wait until it is.
                match self.proofs.check(Recipients::One(key.clone())) {
                    Err(at) => {
                        let ready = at
                            .duration_since(self.context.current())
                            .unwrap_or_default();
                        next_send = now + ready.max(Duration::from_millis(1));
                    }
                    Ok(checked) => {
                        let id = self.next_id;
                        self.next_id = self.next_id.wrapping_add(1);
                        let request = Request {
                            id,
                            held,
                            query: query.clone(),
                        };
                        if let Some(frame) = self.outstanding.send(key.clone(), request) {
                            ids.push(id);
                            let _ = checked.send(frame, false);
                        }
                        next_send = now + RESEND;
                    }
                }
            }
            let until = next_send.min(deadline);
            let recv = self.replies.recv();
            let sleep = self.context.sleep(until.saturating_duration_since(now));
            futures::pin_mut!(recv, sleep);
            match future::select(recv, sleep).await {
                Either::Left((Ok((from, frame)), _)) => {
                    self.budget
                        .charge(frame.len() as u64, 0)
                        .map_err(Stop::Budget)?;
                    if let Received::Answered(request, answer) =
                        self.outstanding.receive(&from, frame.as_ref())
                        && from == key
                        && ids.contains(&request.id)
                    {
                        match answer {
                            Ok(answer) => break Some(Ok(answer)),
                            Err(reject) => break Some(Err(reject)),
                        }
                    }
                }
                Either::Left((Err(e), _)) => {
                    return Err(Stop::Other(format!("The network stopped: {e}.")));
                }
                Either::Right(((), _)) => {}
            }
        };
        for id in ids {
            self.outstanding.expire(&key, id);
        }
        Ok(match result {
            None => Reply::Silent,
            Some(Ok(answer)) => Reply::Answer(answer),
            Some(Err(reject)) => Reply::Rejected(format!("sent a malformed reply ({reject:?})")),
        })
    }

    /// E4 for a bundle against `base`: `Some` higher anchor, `None` for `base` itself.
    fn accept(&mut self, base: &Anchor, bundle: &Bundle) -> Result<Attempt<Option<Anchor>>, Stop> {
        self.budget
            .charge(0, self.committee)
            .map_err(Stop::Budget)?;
        Ok(
            match base.accept(&self.pins, &bundle.header, &bundle.finalization) {
                Ok(next) => Attempt::Ok(next),
                Err(Reject::Lower) => Attempt::Skip("is behind".into()),
                Err(Reject::Alarm) => return Err(Stop::Alarm),
                Err(Reject::OtherChain) => Attempt::Bad("is on a different chain".into()),
                Err(Reject::Evidence) => Attempt::Bad("invalid finality certificate".into()),
                Err(Reject::Terminal) => Attempt::Bad("sent an epoch handoff".into()),
                Err(Reject::Header(_) | Reject::Shape(_)) => {
                    Attempt::Bad("malformed header".into())
                }
            },
        )
    }

    /// S1: the account's verified state at the newest anchor a node proves above `base` (or at
    /// `base` itself). Tries each node not yet failed once, in turn (P1).
    /// `wait` bounds each node's answer (at most B2's 10 s).
    pub async fn state(
        &mut self,
        base: &Anchor,
        account: &Address,
        wait: Duration,
    ) -> Result<State, Stop> {
        self.failures.retain(|f| f.bad_data);
        for node in self.order() {
            match self.state_of(node, base, account, wait).await? {
                Ok(state) => return Ok(state),
                // A bad node is already recorded (P1); anything else is skipped this time.
                Err(why) if !self.bad.contains(&node) => self.fail(node, why, false),
                Err(_) => {}
            }
        }
        Err(self.all_failed())
    }

    /// Whether `node`'s data failed a check in this command (P1).
    pub fn is_bad(&self, node: usize) -> bool {
        self.bad.contains(&node)
    }

    /// How many nodes this command may ask.
    pub fn nodes(&self) -> usize {
        self.nodes.len()
    }

    /// S1 from one named node, for `status` and the home screen (plan P-4): the verified
    /// state, or why that node gave none. A node whose data fails a check is marked bad (P1).
    pub async fn state_of(
        &mut self,
        node: usize,
        base: &Anchor,
        account: &Address,
        wait: Duration,
    ) -> Result<Result<State, String>, Stop> {
        if self.bad.contains(&node) {
            return Ok(Err("sent data that failed verification".into()));
        }
        let key = Key::new(*account.hash());
        let query = Query::State {
            account: key.clone(),
        };
        let attempt = match self.ask(node, query, base.digest, wait).await? {
            Reply::Silent => Attempt::Skip("did not answer".into()),
            Reply::Rejected(why) => Attempt::Bad(why),
            Reply::Answer(Answer::State { proof, anchor }) => {
                self.check_state(base, &key, *proof, anchor)?
            }
            Reply::Answer(Answer::Busy) => Attempt::Skip("is busy".into()),
            Reply::Answer(Answer::Expired) => Attempt::Skip("has no such data".into()),
            Reply::Answer(_) => Attempt::Bad("refused the request".into()),
        };
        Ok(match attempt {
            Attempt::Ok(state) => Ok(state),
            Attempt::Skip(why) => Err(why),
            Attempt::Bad(why) => {
                self.bad_node(node, why.clone());
                Err(why)
            }
        })
    }

    fn bad_node(&mut self, node: usize, why: String) {
        if why == "is on a different chain" {
            crate::output::err(&crate::ui::warn(
                crate::ui::Ink::of(crate::output::Stream::Err),
                &format!("{} is on a different chain; skipped.", self.name(node)),
            ));
        }
        self.fail(node, why, true);
    }

    fn check_state(
        &mut self,
        base: &Anchor,
        key: &Key,
        proof: StateProof,
        anchor: AnchorRef,
    ) -> Result<Attempt<State>, Stop> {
        let (anchor, finalization) = match anchor {
            AnchorRef::Held(d) if d == base.digest => (*base, None),
            AnchorRef::Held(_) => return Ok(Attempt::Bad("omitted an unknown anchor".into())),
            AnchorRef::Sent(bundle) => match self.accept(base, &bundle)? {
                Attempt::Ok(Some(next)) => (next, Some(bundle.finalization)),
                Attempt::Ok(None) => (*base, None),
                Attempt::Skip(why) => return Ok(Attempt::Skip(why)),
                Attempt::Bad(why) => return Ok(Attempt::Bad(why)),
            },
        };
        let leaf = match proof.verify(&anchor.header.state_root, key) {
            Err(_) => return Ok(Attempt::Bad("invalid state proof".into())),
            Ok(None) => None,
            Ok(Some(value)) => match BalanceLeaf::decode(&value) {
                Ok(leaf) => Some(leaf),
                Err(_) => return Ok(Attempt::Bad("invalid balance record".into())),
            },
        };
        Ok(Attempt::Ok(State {
            anchor,
            finalization,
            leaf,
        }))
    }

    /// H1 kind 0: receipt `index` of the block at `height`, verified on a block anchor accepted
    /// by E4 above `base`. `held` is that block's anchor once known, so its bundle is not sent
    /// again.
    pub async fn receipt(
        &mut self,
        base: &Anchor,
        height: u64,
        index: u32,
        held: Option<&(Anchor, Vec<u8>)>,
    ) -> Result<Lookup, Stop> {
        self.failures.retain(|f| f.bad_data);
        let order = self.order();
        if order.is_empty() {
            return Err(self.all_failed());
        }
        for node in order {
            let query = Query::Receipt { height, index };
            let named = held.map_or(Digest::from([0; 32]), |(a, _)| a.digest);
            let wait = Duration::from_secs(2);
            let attempt = match self.ask(node, query, named, wait).await? {
                Reply::Silent => Attempt::Skip("did not answer".into()),
                Reply::Rejected(why) => Attempt::Bad(why),
                Reply::Answer(Answer::Receipt { proof, anchor }) => {
                    self.check_receipt(base, height, index, held, *proof, anchor)?
                }
                Reply::Answer(Answer::Busy) => Attempt::Skip("is busy".into()),
                Reply::Answer(Answer::Expired) => {
                    Attempt::Skip("does not hold that block yet".into())
                }
                Reply::Answer(Answer::Invalid) => return Ok(Lookup::Absent),
                Reply::Answer(_) => Attempt::Bad("refused the request".into()),
            };
            match attempt {
                Attempt::Ok(found) => return Ok(Lookup::Found(Box::new(found))),
                Attempt::Skip(why) => self.fail(node, why, false),
                Attempt::Bad(why) => self.bad_node(node, why),
            }
        }
        Ok(Lookup::NotYet)
    }

    /// Leaves `waited` out of the command's 60 s (B2): the time a person took to answer.
    pub fn exclude(&mut self, waited: Duration) {
        self.started += waited;
    }

    fn check_receipt(
        &mut self,
        base: &Anchor,
        height: u64,
        index: u32,
        held: Option<&(Anchor, Vec<u8>)>,
        proof: ReceiptProof,
        anchor: AnchorRef,
    ) -> Result<Attempt<Found>, Stop> {
        let (anchor, finalization) = match (anchor, held) {
            (AnchorRef::Held(d), Some((a, f))) if d == a.digest => (*a, f.clone()),
            (AnchorRef::Held(_), _) => return Ok(Attempt::Bad("omitted an unknown anchor".into())),
            (AnchorRef::Sent(bundle), _) => match self.accept(base, &bundle)? {
                Attempt::Ok(Some(next)) => (next, bundle.finalization),
                Attempt::Ok(None) => return Ok(Attempt::Bad("sent an old block".into())),
                Attempt::Skip(why) => return Ok(Attempt::Skip(why)),
                Attempt::Bad(why) => return Ok(Attempt::Bad(why)),
            },
        };
        let Ok(header) = Header::decode(&anchor.header.encode()) else {
            return Ok(Attempt::Bad("malformed header".into()));
        };
        match proof.verify(&header, height, index) {
            Ok(verified) => Ok(Attempt::Ok(Found {
                verified,
                leaf_count: proof.branch.leaf_count,
                proof,
                anchor,
                finalization,
            })),
            Err(_) => Ok(Attempt::Bad("invalid receipt proof".into())),
        }
    }

    /// Sends a signed transaction to every node not yet failed (network T1). A node whose link
    /// is not up yet misses it; the caller sends again.
    pub async fn submit(&mut self, tx: &[u8]) {
        for node in 0..self.nodes.len() {
            if self.bad.contains(&node) {
                continue;
            }
            let key = self.nodes[node].clone();
            loop {
                match self.transactions.0.check(Recipients::One(key.clone())) {
                    Ok(checked) => {
                        let _ = checked.send(tx.to_vec(), false);
                        break;
                    }
                    Err(at) => self.context.sleep_until(at).await,
                }
            }
        }
    }

    pub async fn sleep(&self, d: Duration) {
        self.context.sleep(d).await;
    }
}
