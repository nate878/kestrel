//! The hidden `kestrel devnet load <dir>` (M1 PR 9 plan, Task 8): the devnet's load client.
//! It sends transfers from the test phrase's accounts 1–64 over client 0's ingress link to
//! every node (network T1), at 300 a second, as the simulation's load does.
//!
//! It is a load generator, not a wallet: it learns each account's committed nonce and a
//! `recent` block from state proofs it checks only against the replying node's header, and it
//! trusts the devnet for the rest. Like the sim's load:
//! - an account whose keys are not yet stored sends one transfer at a time, carrying its keys;
//!   with its keys stored, it keeps up to `WINDOW` nonces in flight;
//! - an account whose oldest uncommitted transfer is `STALE` old sends again from its
//!   committed nonce, replacing the unconfirmed one (T1).
//!
//! Every 10 s it prints how many of its transfers have committed.
//!
//! With `--first-sends` (M1 PR 10; the sim's `Load::FIRST_SENDS`), the accounts fund new
//! accounts instead of paying each other, and each new account, once its funding commits, sends
//! its first transfer, carrying its keys: about half the transfers then carry keys. With
//! `--times <FILE>` it writes each transfer's ID, when it was sent (ms since the Unix epoch) and
//! whether it carries keys.

use std::collections::{BTreeMap, VecDeque};
use std::path::Path;
use std::time::{Duration, SystemTime};

use commonware_cryptography::sha256::Digest;
use commonware_p2p::authenticated::lookup;
use commonware_p2p::{CheckedSender as _, LimitedSender as _, Receiver as _, Recipients};
use commonware_runtime::{Clock as _, tokio};
use futures::future::{self, Either};
use kestrel_consensus::handshake::{HandshakeSigner, set_process_chain};
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::address::Address;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};
use kestrel_execution::ledger::execute::Params;
use kestrel_execution::ledger::records::BalanceLeaf;
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::state::Key;
use kestrel_node::channels::Limits;
use kestrel_node::config::Devnet;
use kestrel_node::net::{self, Channel};
use kestrel_protocol::header::Header;
use kestrel_protocol::tx::{Keys, Transaction};
use kestrel_wallet::frame::{Kind, Query, Reply, Request, Status};
use kestrel_wallet::proof::StateProof;
use kestrel_wallet::tx::Transfer;

use crate::devnet::{self, Account};

/// Transfers a second (the sim's `Load::FIRST_SENDS` rate).
const RATE: u64 = 300;
/// The test phrase's accounts the load sends from: 1 ..= 64 (account 0 is the wallets').
const FIRST: u32 = 1;
const ACCOUNTS: u32 = 64;
/// Nonces in flight per account once its keys are stored (T2 allows 64).
const WINDOW: u64 = 16;
/// An uncommitted transfer this old is sent again from the committed nonce.
const STALE: Duration = Duration::from_secs(10);
/// How often the load sends what is due and asks for what it polls.
const TICK: Duration = Duration::from_millis(10);
/// State requests a second to each node, under the proof channel's 16 a second (storage P2).
const POLLS: u64 = 12;
/// A request unanswered this long is forgotten.
const EXPIRY: Duration = Duration::from_secs(5);
/// Requests awaited at once.
const OUTSTANDING: usize = 64;
/// A node's tip older than this no longer sets `recent` (a stopped node's).
const TIPS: Duration = Duration::from_secs(30);
/// How often the committed count is printed.
const REPORT: Duration = Duration::from_secs(10);

/// What a new account is funded with: its first send's fees, with room.
const FUNDING: u64 = 10_000_000;
/// The recovery fingerprint every new account names (its recovery key is never used).
const RECOVERY: [u8; 32] = [0x9a; 32];

/// New account `j`'s spending key and address, as the sim's load makes them.
fn fresh(j: u64) -> Result<(CompositeSigningKey, Address), String> {
    let mut seed = [0x5f; 64];
    seed[..8].copy_from_slice(&j.to_be_bytes());
    let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending)
        .map_err(|e| format!("new account {j}: {e:?}"))?;
    let address = Address::wallet_account_from_fingerprint(&key.public_key(), &RECOVERY);
    Ok((key, address))
}

struct Sender {
    account: Account,
    /// The committed nonce, once a proof has shown it.
    committed: Option<u64>,
    /// The committed nonce first seen, from which the count starts.
    first: Option<u64>,
    has_keys: bool,
    next: u64,
    since: SystemTime,
}

struct Load {
    context: tokio::Context,
    params: Params,
    nodes: Vec<ValidatorKey>,
    senders: Vec<Sender>,
    transactions: Channel<tokio::Context>,
    proofs: lookup::Sender<ValidatorKey, tokio::Context>,
    /// Request id → (the node asked, sender index, when it was sent).
    outstanding: BTreeMap<u32, (ValidatorKey, usize, SystemTime)>,
    next_id: u32,
    /// Each node's tip, as its last reply showed it, and when.
    tips: BTreeMap<ValidatorKey, (u64, Digest, SystemTime)>,
    send_cursor: usize,
    poll_cursor: usize,
    sent: u64,
    polled: u64,
    first_sends: bool,
    /// First sends: new accounts funded, oldest first, each with the sender and nonce that
    /// fund it; and the next to fund.
    funded: VecDeque<(usize, u64, u64)>,
    funded_next: u64,
    /// The first sends made.
    firsts: u64,
    /// Where each transfer's ID and send time are written.
    times: Option<std::io::BufWriter<std::fs::File>>,
}

/// Runs the load against the devnet in `dir` until it stops.
pub fn run(dir: &Path, first_sends: bool, times: Option<&Path>) -> Result<(), String> {
    let devnet = Devnet::load(dir, crate::output::devnet())?;
    let genesis = std::fs::read(dir.join(&devnet.genesis))
        .map_err(|e| format!("cannot read the genesis: {e}"))?;
    let chain = Chain::of(&genesis).map_err(|e| format!("the genesis: {e:?}"))?;
    let params = *chain.params();
    set_process_chain(params.chain_id).map_err(|e| format!("the process chain: {e:?}"))?;
    let key = devnet::client_key(dir, 0)?;
    let me: ValidatorKey = key.public_key().into();
    if devnet.clients.first() != Some(&me) {
        return Err("client 0's key file does not match devnet.json".into());
    }
    let times = times.map(create_new).transpose()?;
    let signer = HandshakeSigner::new(key).map_err(|e| format!("the client key: {e:?}"))?;
    let senders = (FIRST..FIRST + ACCOUNTS)
        .map(|i| {
            Ok(Sender {
                account: devnet::test_account(i)?,
                committed: None,
                first: None,
                has_keys: false,
                next: 0,
                since: SystemTime::UNIX_EPOCH,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    let nodes: Vec<(ValidatorKey, _)> = devnet.ingress_addresses()?;
    let public = devnet.public();
    let config = tokio::Config::new();
    commonware_runtime::Runner::start(tokio::Runner::new(config), |context| async move {
        let limits = Limits::compute(&me);
        let client = net::client(&context, signer, &params.chain_id, &limits, &nodes, public)?;
        let load = Load {
            context,
            params,
            nodes: nodes.into_iter().map(|(k, _)| k).collect(),
            senders,
            transactions: client.transactions,
            proofs: client.proofs.0,
            outstanding: BTreeMap::new(),
            next_id: 0,
            tips: BTreeMap::new(),
            send_cursor: 0,
            poll_cursor: 0,
            sent: 0,
            polled: 0,
            first_sends,
            funded: VecDeque::new(),
            // New accounts are this run's own: a restarted load funds others.
            funded_next: now_ms(),
            firsts: 0,
            times,
        };
        load.run(client.proofs.1).await
    })
}

/// The file at `path`, which must not exist: a mistyped path never empties another file.
fn create_new(path: &Path) -> Result<std::io::BufWriter<std::fs::File>, String> {
    std::fs::File::create_new(path)
        .map(std::io::BufWriter::new)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))
}

/// The new account that `funder`'s transfer at `nonce` funds: when that nonce is sent again, the
/// same account as before, so whichever copy commits funds it.
fn fund(
    funded: &mut VecDeque<(usize, u64, u64)>,
    next: &mut u64,
    funder: usize,
    nonce: u64,
) -> u64 {
    if let Some(&(.., j)) = funded.iter().find(|&&(f, n, _)| (f, n) == (funder, nonce)) {
        return j;
    }
    let j = *next;
    *next += 1;
    funded.push_back((funder, nonce, j));
    j
}

/// Takes the oldest new account whose funder's committed nonce has passed its funding's: its
/// funder and itself. One funder that never commits holds up no other's accounts. Those left
/// waiting are at most `WINDOW` a sender, as no funding is sent while one here is ready.
fn ready(
    funded: &mut VecDeque<(usize, u64, u64)>,
    committed: impl Fn(usize) -> Option<u64>,
) -> Option<(usize, u64)> {
    let at = funded
        .iter()
        .position(|&(funder, nonce, _)| committed(funder).is_some_and(|c| c > nonce))?;
    funded.remove(at).map(|(funder, _, j)| (funder, j))
}

/// Milliseconds since the Unix epoch.
fn now_ms() -> u64 {
    let since = SystemTime::now()
        .duration_since(SystemTime::UNIX_EPOCH)
        .unwrap_or_default();
    u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
}

impl Load {
    async fn run(mut self, mut replies: lookup::Receiver<ValidatorKey>) -> Result<(), String> {
        let start = self.context.current();
        let mut next_tick = start;
        let mut next_report = start + REPORT;
        loop {
            let recv = replies.recv();
            let tick = self.context.sleep_until(next_tick);
            futures::pin_mut!(recv, tick);
            match future::select(recv, tick).await {
                Either::Left((Ok((from, frame)), _)) => self.answer(&from, frame.as_ref()),
                Either::Left((Err(e), _)) => return Err(format!("the proof channel: {e}")),
                Either::Right(((), _)) => {
                    let now = self.context.current();
                    let elapsed = now.duration_since(start).unwrap_or_default();
                    self.expire(now);
                    self.poll(elapsed).await;
                    self.send(elapsed, now).await?;
                    if now >= next_report {
                        next_report = now + REPORT;
                        self.report()?;
                    }
                    next_tick = now + TICK;
                }
            }
        }
    }

    fn report(&mut self) -> Result<(), String> {
        let committed: u64 = self
            .senders
            .iter()
            .filter_map(|s| s.committed?.checked_sub(s.first?))
            .sum();
        let height = self.tips.values().map(|(h, ..)| *h).max().unwrap_or(0);
        let firsts = if self.first_sends {
            format!(", {} first sends sent", self.firsts)
        } else {
            String::new()
        };
        crate::output::out(&format!(
            "load: {committed} transfers committed, height {height}{firsts}"
        ));
        Ok(())
    }

    fn expire(&mut self, now: SystemTime) {
        self.outstanding
            .retain(|_, (_, _, sent)| now.duration_since(*sent).unwrap_or_default() < EXPIRY);
    }

    /// Asks each node, in turn, for the next account's state, `POLLS` a second per node.
    async fn poll(&mut self, elapsed: Duration) {
        let due = elapsed.as_millis() as u64 * POLLS * self.nodes.len() as u64 / 1_000;
        while self.polled < due && self.outstanding.len() < OUTSTANDING {
            self.polled += 1;
            let i = self.poll_cursor;
            self.poll_cursor = (i + 1) % self.senders.len();
            let node = self.nodes[(self.polled as usize) % self.nodes.len()].clone();
            let id = self.next_id;
            self.next_id = self.next_id.wrapping_add(1);
            let request = Request {
                id,
                held: Digest::from([0; 32]),
                query: Query::State {
                    account: Key::new(*self.senders[i].account.address.hash()),
                },
            };
            if let Ok(checked) = self.proofs.check(Recipients::One(node.clone())) {
                let _ = checked.send(request.encode(), false);
                self.outstanding
                    .insert(id, (node.clone(), i, self.context.current()));
            }
        }
        self.polled = self.polled.max(due);
    }

    /// A reply to one of the outstanding requests: the account's committed nonce, and the
    /// replying node's tip as `recent`. Anything else is dropped.
    fn answer(&mut self, from: &ValidatorKey, frame: &[u8]) {
        let Some(id) = Reply::id(frame) else { return };
        // Only the node asked answers a request.
        if self
            .outstanding
            .get(&id)
            .is_none_or(|(asked, ..)| asked != from)
        {
            return;
        }
        let Some((_, i, _)) = self.outstanding.remove(&id) else {
            return;
        };
        let Ok(Reply {
            status:
                Status::Proof {
                    proof,
                    bundle: Some(bundle),
                },
            ..
        }) = Reply::decode(frame, Kind::State)
        else {
            return;
        };
        let (Ok(header), Ok(proof)) = (Header::decode(&bundle.header), StateProof::decode(&proof))
        else {
            return;
        };
        let address = self.senders[i].account.address;
        let Ok(Some(value)) = proof.verify(&header.state_root, &Key::new(*address.hash())) else {
            return;
        };
        let Ok(leaf) = BalanceLeaf::decode(&value) else {
            return;
        };
        let now = self.context.current();
        // An equal height refreshes the tip's time: a node that answers stays live.
        if self
            .tips
            .get(from)
            .is_none_or(|(h, ..)| header.height >= *h)
        {
            self.tips
                .insert(from.clone(), (header.height, header.digest, now));
        }
        let sender = &mut self.senders[i];
        sender.first.get_or_insert(leaf.nonce);
        if sender.committed.is_none_or(|c| leaf.nonce > c) {
            sender.committed = Some(leaf.nonce);
            // Its oldest uncommitted transfer is now a later one: `STALE` counts from here.
            sender.since = now;
            sender.has_keys = leaf.has_keys;
        }
    }

    /// `recent`: the lowest tip among the nodes heard from in the last `TIPS`, so every live
    /// node holds it (execution V2).
    fn recent(&self, now: SystemTime) -> Option<Digest> {
        self.tips
            .values()
            .filter(|(.., at)| now.duration_since(*at).unwrap_or_default() < TIPS)
            .min_by_key(|(h, ..)| *h)
            .map(|(_, digest, _)| *digest)
    }

    /// Sends the transfers due at `RATE` a second, each to every node.
    async fn send(&mut self, elapsed: Duration, now: SystemTime) -> Result<(), String> {
        let due = elapsed.as_millis() as u64 * RATE / 1_000;
        while self.sent < due {
            self.sent += 1;
            let Some(tx) = self.next(now) else {
                // The offered load is the cap: a slot with no account free is skipped.
                continue;
            };
            self.time(&tx)?;
            let frame = tx.encode();
            for node in self.nodes.clone() {
                loop {
                    match self.transactions.0.check(Recipients::One(node.clone())) {
                        Ok(checked) => {
                            let _ = checked.send(frame.clone(), false);
                            break;
                        }
                        Err(at) => self.context.sleep_until(at).await,
                    }
                }
            }
        }
        // `scripts/measure.py` reads the file while the load runs.
        if let Some(times) = &mut self.times {
            std::io::Write::flush(times).map_err(|e| format!("the send times: {e}"))?;
        }
        Ok(())
    }

    /// First sends: the next new account that is ready sends.
    fn first_send(&mut self, recent: Digest) -> Option<Transaction> {
        let (funder, j) = ready(&mut self.funded, |i| self.senders[i].committed)?;
        let (key, sender) = fresh(j).ok()?;
        let transfer = Transfer {
            sender,
            nonce: 0,
            recent,
            keys: Some(Keys {
                public_key: *key.public_key().as_bytes(),
                recovery: RECOVERY,
            }),
            to: self.senders[funder].account.address,
            amount: 1,
            tip: 0,
        };
        let tx = transfer.sign(&key, &self.params).ok()?;
        self.firsts += 1;
        Some(tx)
    }

    /// Writes `tx`'s ID, the time now and whether it carries keys.
    fn time(&mut self, tx: &Transaction) -> Result<(), String> {
        use std::io::Write as _;
        if let Some(times) = &mut self.times {
            let id = kestrel_node::config::hex(&tx.id());
            writeln!(times, "{id} {} {}", now_ms(), u8::from(tx.keys.is_some()))
                .map_err(|e| format!("the send times: {e}"))?;
        }
        Ok(())
    }

    /// The next transfer: from the first account, after the last one served, that may send.
    fn next(&mut self, now: SystemTime) -> Option<Transaction> {
        let recent = self.recent(now)?;
        if let Some(first) = self.first_send(recent) {
            return Some(first);
        }
        let n = self.senders.len();
        for _ in 0..n {
            let i = self.send_cursor;
            self.send_cursor = (i + 1) % n;
            let next = self.senders[(i + 1) % n].account.address;
            let sender = &mut self.senders[i];
            let Some(committed) = sender.committed else {
                continue;
            };
            let stale = now.duration_since(sender.since).unwrap_or_default() > STALE;
            if sender.next < committed || (sender.next > committed && stale) {
                sender.next = committed;
            }
            if sender.next == committed {
                sender.since = now;
            }
            let window = if sender.has_keys { WINDOW } else { 1 };
            if sender.next.saturating_sub(committed) >= window || sender.next == u64::MAX {
                continue;
            }
            let (to, amount) = if self.first_sends {
                let j = fund(&mut self.funded, &mut self.funded_next, i, sender.next);
                let Ok((_, address)) = fresh(j) else {
                    continue;
                };
                (address, FUNDING)
            } else {
                (next, 1)
            };
            let transfer = Transfer {
                sender: sender.account.address,
                nonce: sender.next,
                recent,
                keys: (!sender.has_keys).then(|| sender.account.keys.clone()),
                to,
                amount,
                tip: 0,
            };
            let Ok(tx) = transfer.sign(&sender.account.key, &self.params) else {
                continue;
            };
            sender.next += 1;
            return Some(tx);
        }
        None
    }
}

#[cfg(test)]
#[path = "load_tests.rs"]
mod tests;
