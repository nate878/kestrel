//! The measurement runs' load (decision 0041, D-5): real transfers, signed by genesis-funded
//! accounts and submitted to every running member's admission, as PR 7's transaction channel
//! will hand them over.
//!
//! - **Rate:** `rate` transfers a second, evenly spaced, from the run's start. A slot that finds
//!   no account allowed to send is skipped: the offered load is the cap.
//! - **One at a time until the keys commit** (decision 0039, D-1): an account whose keys are not
//!   yet in state sends its next transfer only once the last one committed. With its keys
//!   stored, it keeps up to `WINDOW` nonces in flight.
//! - **Stale sends:** an account whose oldest uncommitted transfer is `STALE` old sends again
//!   from its committed nonce (a transfer dropped everywhere would otherwise block it).
//! - **`recent`** names the lowest committed tip among running members, which every one of them
//!   holds; nonces are read from the highest.
//! - **Arrival:** each transfer's submission time is kept by ID, for the payment proxy
//!   (`meter.rs`).
//! - **First sends** (`fresh`): genesis allows at most 512 accounts, so a run cannot fund a
//!   fresh account per transfer at genesis. Instead the genesis accounts fund new accounts, and
//!   each new account, once its funding commits, sends its first transfer, carrying its keys.
//!   About half the transfers then carry keys.
//!
//! Signing is hedged, as a wallet signs, with randomness from the run's seed so the run stays
//! reproducible (`sign_hedged_for_test`).

use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;

use commonware_cryptography::sha256::Digest;
use commonware_parallel::Sequential;
use commonware_runtime::{Clock as _, Handle, Spawner as _, deterministic};
use commonware_storage::translator::EightCap;
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::address::Address;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN};
use kestrel_crypto::context::{CompositeContext, CompositeRole};
use kestrel_execution::ledger::execute::{Params, View};
use kestrel_node::app::Shared;
use kestrel_node::store::StoreTask;
use kestrel_protocol::genesis::GenesisAccount;
use kestrel_protocol::tx::{Keys, Transaction, Transfer};
use rand::SeedableRng as _;
use rand::rngs::StdRng;

use crate::coded::ns::Ns;
use crate::meter::ms;

/// Each account's genesis balance: far above any run's fees.
pub const FUNDS: u64 = 1_000_000_000_000;
/// The accounts of a loaded run that reuses its accounts.
const ACCOUNTS: usize = 64;
/// Nonces in flight per account once its keys are stored (T2 allows 64).
const WINDOW: u64 = 16;
/// An uncommitted transfer this old is sent again from the committed nonce.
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

    /// The spare account's transfer of 1 to the first load account, signed with randomness from
    /// `seed`; it carries the account's keys when `keys`.
    pub fn spare_transfer(
        &self,
        params: &Params,
        nonce: u64,
        recent: Digest,
        keys: bool,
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

/// A running member, as the load reaches it.
#[derive(Clone)]
pub struct Target {
    pub admission: Shared<Ns, ValidatorKey>,
    pub store: StoreTask<Ns, EightCap, Sequential>,
}

/// Each member's target while it runs (`None` while it is down).
pub type Targets = Arc<Mutex<Vec<Option<Target>>>>;
/// Each transfer's submission time (ms), by ID.
pub type Arrivals = Arc<Mutex<BTreeMap<[u8; 32], u64>>>;

/// One account's sending state.
#[derive(Clone, Copy, Default)]
struct Sending {
    next: u64,
    /// When the oldest transfer still uncommitted was sent (ms).
    since: u64,
}

struct Generator {
    context: deterministic::Context,
    load: Load,
    wallets: Arc<Wallets>,
    params: Params,
    targets: Targets,
    arrivals: Arrivals,
    peer: ValidatorKey,
    rng: StdRng,
    sending: Vec<Sending>,
    cursor: usize,
    /// First sends: the next new account to fund, and those funded, oldest first.
    funded_next: usize,
    funded: std::collections::VecDeque<usize>,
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
    peer: ValidatorKey,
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
            peer,
            rng: StdRng::seed_from_u64(seed),
            sending: vec![Sending::default(); n],
            cursor: 0,
            funded_next: 0,
            funded: std::collections::VecDeque::new(),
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
        let bytes = tx.encode();
        for target in &live {
            // The store's read lock, then admission's: the order the node's delivery takes them.
            let shared = target.store.shared();
            let slot = shared.read().await;
            let Some(store) = slot.as_ref() else {
                continue;
            };
            let mut admission = target.admission.lock().await;
            // Dropped transfers stay dropped, as the network would drop them.
            let _ = admission.receive(self.peer.clone(), &bytes, store).await;
        }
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
        // First sends: the oldest new account whose funding committed sends first.
        if self.load.fresh
            && let Some(&j) = self.funded.front()
        {
            let (key, address) = fresh(j);
            if view.account(&address).await.ok().flatten().is_some() {
                self.funded.pop_front();
                let to = self.wallets.addresses[j % n];
                let keys = Some(Keys {
                    public_key: *key.public_key().as_bytes(),
                    recovery: RECOVERY,
                });
                return Some(self.sign_with(&key, address, 0, recent, keys, to, 1));
            }
        }
        for _ in 0..n {
            let i = self.cursor;
            self.cursor = (i + 1) % n;
            let address = self.wallets.addresses[i];
            let account = view.account(&address).await.ok()??;
            let committed = account.leaf.nonce;
            let sending = &mut self.sending[i];
            if sending.next < committed
                || (sending.next > committed
                    && now.saturating_sub(sending.since) > STALE.as_millis() as u64)
            {
                sending.next = committed;
            }
            if sending.next == committed {
                sending.since = now;
            }
            let window = if account.leaf.has_keys { WINDOW } else { 1 };
            if sending.next - committed >= window {
                continue;
            }
            let nonce = sending.next;
            sending.next += 1;
            let keys = (!account.leaf.has_keys).then(|| Keys {
                public_key: *self.wallets.keys[i].public_key().as_bytes(),
                recovery: RECOVERY,
            });
            let (to, amount) = if self.load.fresh {
                // Fund the next new account.
                let j = self.funded_next;
                self.funded_next += 1;
                self.funded.push_back(j);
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
            &mut self.rng,
        )
    }
}

/// Hands `tx` to each of `targets`' admission, as the client sends to every validator (T1).
pub async fn submit(targets: &[Target], peer: &ValidatorKey, tx: &Transaction) {
    let bytes = tx.encode();
    for target in targets {
        let shared = target.store.shared();
        let slot = shared.read().await;
        let Some(store) = slot.as_ref() else {
            continue;
        };
        let mut admission = target.admission.lock().await;
        let _ = admission.receive(peer.clone(), &bytes, store).await;
    }
}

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
    rng: &mut StdRng,
) -> Transaction {
    {
        let mut tx = Transaction {
            chain_id: params.chain_id,
            sender,
            nonce,
            recent,
            max_fee_per_byte: params.fee_per_byte,
            tip: 0,
            keys,
            transfer: Transfer {
                recipient: to,
                amount,
                reference: nonce,
            },
            signature: [0; SIGNATURE_LEN],
        };
        let context = CompositeContext::new(CompositeRole::Tx, &tx.chain_id);
        tx.signature = key
            .sign_hedged_for_test(&context, &tx.message(), rng)
            .expect("an account key signs transfers");
        tx
    }
}

/// The member's verifier: takes queued transfers through T3's budget into the pool, as PR 7's
/// transaction channel will. It runs under the member's context and stops with it.
pub fn verify(context: Ns, target: Target) -> Handle<()> {
    use commonware_runtime::Spawner as _;
    context.spawn(move |context| async move {
        loop {
            let progressed = {
                let shared = target.store.shared();
                let slot = shared.read().await;
                let Some(store) = slot.as_ref() else {
                    return;
                };
                let mut admission = target.admission.lock().await;
                let mut progressed = false;
                while let Ok(Some(_)) = admission.verify_next(store).await {
                    progressed = true;
                }
                progressed || admission.queued() > 0
            };
            // Back sooner while the queue holds work the budget held back.
            let wait = if progressed { 1 } else { 10 };
            commonware_runtime::Clock::sleep(&context, Duration::from_millis(wait)).await;
        }
    })
}
