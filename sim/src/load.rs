//! The measurement runs' load (decision 0041, D-5; decision 0052, D-3): real transfers, signed
//! by genesis-funded accounts and sent by one client over the ingress network's transaction
//! channel to every running member (network T1), each as soon as the channel's quota allows.
//!
//! - **Rate:** `rate` transfers a second, evenly spaced, from the run's start. A slot that finds
//!   no account allowed to send is skipped: the offered load is the cap.
//! - **One at a time until the keys commit** (decision 0039, D-1): an account whose keys are not
//!   yet in state sends its next transfer only once the last one committed. With its keys
//!   stored, it keeps up to `WINDOW` nonces in flight.
//! - **Stale sends:** an account none of whose transfers has committed for `STALE` sends again
//!   from its committed nonce, replacing the unconfirmed one by reusing its nonce (T1): at most
//!   one of them commits.
//! - **`recent`** names the lowest committed tip among running members, which every one of them
//!   holds; nonces are read from the highest.
//! - **Arrival:** each transfer's send time at the client is kept by ID, for the payment proxy
//!   (`meter.rs`), which so includes the client's link.
//! - **First sends** (`fresh`): genesis allows at most 512 accounts, so a run cannot fund a
//!   fresh account per transfer at genesis. Instead the genesis accounts fund new accounts, and
//!   each new account, once its funding commits, sends its first transfer, carrying its keys.
//!   About half the transfers then carry keys. A funding sent again funds the same account, and
//!   a funder that never commits holds up only the accounts it funds.
//!
//! Signing is hedged, as a wallet signs, with randomness from the run's seed so the run stays
//! reproducible (`sign_hedged_for_test`).

use std::collections::{BTreeMap, VecDeque};
use std::sync::Arc;
use std::time::Duration;

use commonware_cryptography::sha256::Digest;
use commonware_p2p::simulated;
use commonware_parallel::Sequential;
use commonware_runtime::{Clock as _, Handle, Spawner as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::address::Address;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};
use kestrel_crypto::context::{CompositeContext, CompositeRole};
use kestrel_execution::ledger::execute::{Params, View};
use kestrel_node::app::Shared;
use kestrel_node::store::StoreTask;
use kestrel_protocol::genesis::GenesisAccount;
use kestrel_protocol::tx::{Keys, Transaction};
use rand::SeedableRng as _;
use rand::rngs::StdRng;

use crate::coded::ingress::send_to_each;
use crate::coded::ns::Ns;
use crate::meter::ms;

/// Each account's genesis balance: far above any run's fees.
pub const FUNDS: u64 = 1_000_000_000_000;
/// The accounts of a loaded run that reuses its accounts.
const ACCOUNTS: usize = 64;
/// Nonces in flight per account once its keys are stored (T2 allows 64).
const WINDOW: u64 = 16;
/// An account that has waited this long for a commit sends again from its committed nonce.
const STALE: Duration = Duration::from_secs(10);
/// How often the generator sends what is due.
const TICK: Duration = Duration::from_millis(10);
/// The recovery fingerprint every load account names (its recovery key is never used).
const RECOVERY: [u8; 32] = [0x9a; 32];

/// The offered load.
#[derive(Clone, Copy, Debug)]
pub struct Load {
    /// Transfers a second.
    pub rate: u64,
    /// First sends: the genesis accounts fund new accounts, each of which sends one transfer
    /// carrying its keys.
    pub fresh: bool,
    /// Genesis also funds the spare account, which only the scenario sends from.
    pub spare: bool,
}

impl Load {
    /// T10 "idle": no transfers; the leaders build empty blocks.
    pub const IDLE: Self = Self {
        rate: 0,
        fresh: false,
        spare: false,
    };
    /// T10 "loaded": 300 transfers a second.
    pub const LOADED: Self = Self {
        rate: 300,
        fresh: false,
        spare: false,
    };
    /// As `LOADED`, half the transfers new accounts' first sends, carrying their keys.
    pub const FIRST_SENDS: Self = Self {
        rate: 300,
        fresh: true,
        spare: false,
    };

    fn accounts(&self) -> usize {
        if self.rate > 0 { ACCOUNTS } else { 1 }
    }
}

/// New account `j`'s spending key and address (first sends).
fn fresh(j: usize) -> (CompositeSigningKey, Address) {
    let mut seed = [0x5f; 64];
    seed[..8].copy_from_slice(&(j as u64).to_be_bytes());
    let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending)
        .expect("an account seed");
    let address = Address::wallet_account_from_fingerprint(&key.public_key(), &RECOVERY);
    (key, address)
}

/// What a new account is funded with: its first send's fees, with room.
const FUNDING: u64 = 10_000_000;

/// The load's accounts: spending keys from their index, funded at genesis without keys. The
/// spare account is funded too, and only a scenario sends from it (`Coded::spare_transfer`).
pub struct Wallets {
    keys: Vec<CompositeSigningKey>,
    pub addresses: Vec<Address>,
    spare: CompositeSigningKey,
    pub spare_address: Address,
    with_spare: bool,
}

impl Wallets {
    pub fn new(load: &Load) -> Self {
        let keys: Vec<CompositeSigningKey> = (0..load.accounts())
            .map(|i| {
                let mut seed = [0xa5; 64];
                seed[..8].copy_from_slice(&(i as u64).to_be_bytes());
                CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending)
                    .expect("an account seed")
            })
            .collect();
        let addresses = keys
            .iter()
            .map(|k| Address::wallet_account_from_fingerprint(&k.public_key(), &RECOVERY))
            .collect();
        let spare = CompositeSigningKey::from_bytes(&[0x5a; 64], CompositePurpose::AccountSpending)
            .expect("an account seed");
        let spare_address =
            Address::wallet_account_from_fingerprint(&spare.public_key(), &RECOVERY);
        Self {
            keys,
            addresses,
            spare,
            spare_address,
            with_spare: load.spare,
        }
    }

    /// The spare account's transfer of 1 to the first load account with `tip`, signed with
    /// randomness from `seed`; it carries the account's keys when `keys`.
    #[allow(clippy::too_many_arguments)]
    pub fn spare_transfer(
        &self,
        params: &Params,
        nonce: u64,
        recent: Digest,
        keys: bool,
        tip: u64,
        seed: u64,
    ) -> Transaction {
        let keys = keys.then(|| Keys {
            public_key: *self.spare.public_key().as_bytes(),
            recovery: RECOVERY,
        });
        let mut rng = StdRng::seed_from_u64(seed);
        let to = self.addresses[0];
        sign(
            &self.spare,
            params,
            self.spare_address,
            nonce,
            recent,
            keys,
            to,
            1,
            tip,
            &mut rng,
        )
    }

    /// The accounts as genesis lists them.
    pub fn genesis(&self) -> Vec<GenesisAccount> {
        self.addresses
            .iter()
            .chain(self.with_spare.then_some(&self.spare_address))
            .map(|&address| GenesisAccount {
                address,
                balance: FUNDS,
                keys: None,
            })
            .collect()
    }
}

/// A running member, as the load reaches it: its key on the ingress network, and its store,
/// read for nonces and `recent` (the generator's bookkeeping, not what it sends). Its
/// admission is for the scenarios' checks of its pool.
#[derive(Clone)]
pub struct Target {
    pub key: ValidatorKey,
    pub store: StoreTask<Ns, EightCap, Sequential>,
    pub admission: Shared<Ns, ValidatorKey>,
    /// The member's sync requests (decision 0053).
    pub fetch: kestrel_node::sync::fetch::Fetch,
}

/// The load client's transaction sender on the ingress network.
pub type Sender = simulated::Sender<ValidatorKey, deterministic::Context>;

/// Each member's target while it runs (`None` while it is down).
pub type Targets = Arc<Mutex<Vec<Option<Target>>>>;
/// Each transfer's submission time (ms), by ID.
pub type Arrivals = Arc<Mutex<BTreeMap<[u8; 32], u64>>>;

/// One account's sending state.
#[derive(Clone, Copy, Default)]
struct Sending {
    next: u64,
    /// The highest committed nonce seen.
    committed: u64,
    /// When it last had nothing uncommitted, or saw a transfer commit (ms).
    since: u64,
}

impl Sending {
    /// Takes the account's committed nonce as `read` at `now`, and moves `next` back to it when
    /// the account has waited `STALE` for a commit. A committed nonce never falls: a lower one
    /// is read when the most advanced member went down.
    fn update(&mut self, read: u64, now: u64) {
        let committed = read.max(self.committed);
        if committed > self.committed {
            self.committed = committed;
            self.since = now;
        }
        let stale = now.saturating_sub(self.since) > STALE.as_millis() as u64;
        if self.next < committed || (self.next > committed && stale) {
            self.next = committed;
        }
        if self.next == committed {
            self.since = now;
        }
    }

    /// Whether its keys are stored: a load account starts without them, and its first transfer
    /// to commit stores them.
    const fn has_keys(&self) -> bool {
        self.committed > 0
    }

    /// Whether the nonces in flight leave room for `next`.
    const fn may_send(&self) -> bool {
        self.next - self.committed < if self.has_keys() { WINDOW } else { 1 }
    }
}

/// The new accounts funded and not yet sending, oldest first: funder, its nonce, the account.
type Funded = VecDeque<(usize, u64, usize)>;

/// The new account that `funder`'s transfer at `nonce` funds: when that nonce is sent again, the
/// same account as before, so whichever copy commits funds it.
fn fund(funded: &mut Funded, next: &mut usize, funder: usize, nonce: u64) -> usize {
    if let Some(&(.., j)) = funded.iter().find(|&&(f, n, _)| (f, n) == (funder, nonce)) {
        return j;
    }
    let j = *next;
    *next += 1;
    funded.push_back((funder, nonce, j));
    j
}

/// Takes the oldest new account whose funder's committed nonce has passed its funding's.
fn ready(funded: &mut Funded, committed: impl Fn(usize) -> u64) -> Option<usize> {
    let at = funded
        .iter()
        .position(|&(funder, nonce, _)| committed(funder) > nonce)?;
    funded.remove(at).map(|(.., j)| j)
}

struct Generator {
    context: deterministic::Context,
    load: Load,
    wallets: Arc<Wallets>,
    params: Params,
    targets: Targets,
    arrivals: Arrivals,
    sender: Sender,
    rng: StdRng,
    sending: Vec<Sending>,
    cursor: usize,
    /// First sends: the next new account to fund, and those waiting for their funding.
    funded_next: usize,
    funded: Funded,
}

/// Starts the load: `rate` transfers a second to every running member, from now on.
#[allow(clippy::too_many_arguments)]
pub fn spawn(
    context: deterministic::Context,
    load: Load,
    wallets: Arc<Wallets>,
    params: Params,
    targets: Targets,
    arrivals: Arrivals,
    sender: Sender,
    seed: u64,
) -> Handle<()> {
    context.spawn(move |context| async move {
        if load.rate == 0 {
            return;
        }
        let n = wallets.keys.len();
        let mut generator = Generator {
            context,
            load,
            wallets,
            params,
            targets,
            arrivals,
            sender,
            rng: StdRng::seed_from_u64(seed),
            sending: vec![Sending::default(); n],
            cursor: 0,
            funded_next: 0,
            funded: VecDeque::new(),
        };
        let start = ms(generator.context.current());
        let mut sent = 0u64;
        loop {
            generator.context.sleep(TICK).await;
            let due = load.rate * (ms(generator.context.current()) - start) / 1000;
            while sent < due {
                sent += 1;
                generator.send_one().await;
            }
        }
    })
}

impl Generator {
    /// The running members' stores, lowest committed height first.
    fn live(&self) -> Vec<Target> {
        let mut live: Vec<Target> = self.targets.lock().iter().flatten().cloned().collect();
        live.sort_by_key(|t| t.store.committed());
        live
    }

    /// Sends the next transfer some account may send, if any.
    async fn send_one(&mut self) {
        let live = self.live();
        let (Some(lowest), Some(highest)) = (live.first(), live.last()) else {
            return;
        };
        let recent = lowest.store.published().tip().header.digest;
        let Some(tx) = self.next(highest, recent).await else {
            return;
        };
        let now = ms(self.context.current());
        self.arrivals.lock().entry(tx.id()).or_insert(now);
        let to: Vec<ValidatorKey> = live.iter().map(|t| t.key.clone()).collect();
        // Dropped transfers stay dropped, as the network would drop them.
        send_to_each(&self.context, &mut self.sender, &to, &tx.encode()).await;
    }

    /// The next transfer: from the first account, after the last one served, that may send.
    async fn next(&mut self, reference: &Target, recent: Digest) -> Option<Transaction> {
        let n = self.wallets.keys.len();
        let now = ms(self.context.current());
        let shared = reference.store.shared();
        let slot = shared.read().await;
        let store = slot.as_ref()?;
        let view = View {
            state: store.state(),
            parent: None,
        };
        // First sends: a new account whose funding committed sends first.
        if self.load.fresh
            && let Some(j) = ready(&mut self.funded, |i| self.sending[i].committed)
        {
            let (key, address) = fresh(j);
            let to = self.wallets.addresses[j % n];
            let keys = Some(Keys {
                public_key: *key.public_key().as_bytes(),
                recovery: RECOVERY,
            });
            return Some(self.sign_with(&key, address, 0, recent, keys, to, 1));
        }
        for _ in 0..n {
            let i = self.cursor;
            self.cursor = (i + 1) % n;
            let address = self.wallets.addresses[i];
            let account = view.account(&address).await.ok()??;
            let sending = &mut self.sending[i];
            sending.update(account.leaf.nonce, now);
            if !sending.may_send() {
                continue;
            }
            let nonce = sending.next;
            sending.next += 1;
            let keys = (!sending.has_keys()).then(|| Keys {
                public_key: *self.wallets.keys[i].public_key().as_bytes(),
                recovery: RECOVERY,
            });
            let (to, amount) = if self.load.fresh {
                // Fund the next new account.
                let j = fund(&mut self.funded, &mut self.funded_next, i, nonce);
                (fresh(j).1, FUNDING)
            } else {
                (self.wallets.addresses[(i + 1) % n], 1)
            };
            let wallets = self.wallets.clone();
            let sender = wallets.addresses[i];
            return Some(self.sign_with(&wallets.keys[i], sender, nonce, recent, keys, to, amount));
        }
        None
    }

    #[allow(clippy::too_many_arguments)]
    fn sign_with(
        &mut self,
        key: &CompositeSigningKey,
        sender: Address,
        nonce: u64,
        recent: Digest,
        keys: Option<Keys>,
        to: Address,
        amount: u64,
    ) -> Transaction {
        let params = self.params;
        sign(
            key,
            &params,
            sender,
            nonce,
            recent,
            keys,
            to,
            amount,
            0,
            &mut self.rng,
        )
    }
}

/// Sends `tx` from a client to each of `targets` over the ingress network (T1).
pub async fn submit(
    context: &deterministic::Context,
    sender: &mut Sender,
    targets: &[Target],
    tx: &Transaction,
) {
    let to: Vec<ValidatorKey> = targets.iter().map(|t| t.key.clone()).collect();
    send_to_each(context, sender, &to, &tx.encode()).await;
}

/// `kestrel-wallet`'s transfer (the one copy), signed hedged with `rng` so the run stays
/// reproducible.
#[allow(clippy::too_many_arguments)]
fn sign(
    key: &CompositeSigningKey,
    params: &Params,
    sender: Address,
    nonce: u64,
    recent: Digest,
    keys: Option<Keys>,
    to: Address,
    amount: u64,
    tip: u64,
    rng: &mut StdRng,
) -> Transaction {
    let mut tx = kestrel_wallet::tx::Transfer {
        sender,
        nonce,
        recent,
        keys,
        to,
        amount,
        tip,
    }
    .unsigned(params);
    let context = CompositeContext::new(CompositeRole::Tx, &tx.chain_id);
    tx.signature = key
        .sign_hedged_for_test(&context, &tx.message(), rng)
        .expect("an account key signs transfers");
    tx
}

#[cfg(test)]
#[path = "load_tests.rs"]
mod tests;
