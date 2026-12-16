//! `kestrel devnet init <dir> --validators n` (network D1, D2; decision 0054, D-3): a fresh
//! devnet in `dir`, staged beside it and renamed into place last.
//!
//! Order (D2): each node's signer record is provisioned (signer K7) and exports only its public
//! key; the genesis is built from those keys; each record is bound to the genesis's chain
//! (K8); then each node's stores are created from the genesis. Every node runs in its own
//! runtime, whose storage directory is the node's, so the node's own start opens exactly what
//! init wrote.

use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::time::{SystemTime, UNIX_EPOCH};

use commonware_cryptography::{Hasher as _, Sha256};
use commonware_runtime::{Runner as _, Supervisor as _, tokio};
use futures::channel::oneshot;
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::address::{Address, fingerprint};
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, PRIVATE_KEY_LEN};
use kestrel_crypto::context::Suite;
use kestrel_crypto::kdf::{self, Network, Phrase};
use kestrel_node::config::{Devnet, NodeEntry};
use kestrel_protocol::genesis::{EPOCH_LENGTH_M1, Genesis, GenesisAccount, chain_id};
use kestrel_protocol::tx::Keys;
use zeroize::Zeroizing;

/// The published test phrase (crypto vectors `kdf.json`): the devnet's accounts, so test
/// balances are reproducible (D1). Never a validator's key.
pub const TEST_PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon \
     abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon \
     abandon abandon abandon abandon art";
/// The test phrase's accounts funded at genesis: account 0 is the wallets' (9c), 1–64 the
/// load client's.
pub const ACCOUNTS: u32 = 65;
/// Each account's genesis balance.
pub const FUNDS: u64 = 1_000_000_000_000;
/// The devnet's client keys (decision 0052): client 0 is the load client's, 1–3 the wallets'.
pub const CLIENTS: usize = 4;
/// Node i listens on `CONSENSUS_BASE + i` and `INGRESS_BASE + i`, on loopback.
const CONSENSUS_BASE: u16 = 30_000;
const INGRESS_BASE: u16 = 31_000;
/// Each member's weight: equal stake.
const WEIGHT: u64 = 100;

/// D1: n = 3f + 1 (consensus W1, equal weights), at most 19.
pub fn admits(n: usize) -> bool {
    (4..=19).contains(&n) && (n - 1).is_multiple_of(3)
}

/// One of the test phrase's accounts: its spending key, and its keys as a transaction carries
/// them on its first send.
pub struct Account {
    pub key: CompositeSigningKey,
    pub keys: Keys,
    pub address: Address,
}

/// The test phrase's account `index` (crypto K3, testnet).
pub fn test_account(index: u32) -> Result<Account, String> {
    let seed = Phrase::parse(TEST_PHRASE)
        .map_err(|e| format!("the test phrase: {e:?}"))?
        .seed();
    let key = kdf::account_spending_key(&seed, Network::Testnet, index)
        .map_err(|e| format!("account {index}: {e:?}"))?;
    let recovery = kdf::account_recovery_key(&seed, Network::Testnet, index)
        .map_err(|e| format!("account {index}: {e:?}"))?
        .public_key();
    let address = Address::wallet_account(&key.public_key(), &recovery);
    let keys = Keys {
        public_key: *key.public_key().as_bytes(),
        recovery: fingerprint(&recovery),
    };
    Ok(Account { key, keys, address })
}

/// Client `k`'s key file in a devnet directory.
pub fn client_key_path(dir: &Path, k: usize) -> PathBuf {
    dir.join("clients").join(format!("client-{k}.key"))
}

/// Reads client `k`'s key from `dir`.
pub fn client_key(dir: &Path, k: usize) -> Result<CompositeSigningKey, String> {
    let path = client_key_path(dir, k);
    let bytes = Zeroizing::new(
        std::fs::read(&path).map_err(|e| format!("cannot read {}: {e}", path.display()))?,
    );
    let seed: &[u8; PRIVATE_KEY_LEN] = bytes
        .as_slice()
        .try_into()
        .map_err(|_| format!("{} does not hold a key", path.display()))?;
    CompositeSigningKey::from_bytes(seed, CompositePurpose::ValidatorConsensus)
        .map_err(|e| format!("{} does not hold a key: {e:?}", path.display()))
}

fn plain_name(dir: &Path) -> Result<&str, String> {
    dir.file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| "the devnet directory needs a plain name".into())
}

/// This init's staging directory beside `dir`: its own, by process, so two inits never share
/// one. An interrupted init leaves it; the next init removes it.
fn staging(dir: &Path) -> Result<PathBuf, String> {
    let name = plain_name(dir)?;
    let staging = kestrel_node::config::STAGING;
    Ok(dir.with_file_name(format!(".{name}{staging}{}", std::process::id())))
}

/// Removes the staging directories earlier inits of `dir` left.
fn remove_stale_staging(dir: &Path) -> Result<(), String> {
    let prefix = format!(".{}{}", plain_name(dir)?, kestrel_node::config::STAGING);
    let parent = match dir.parent() {
        Some(p) if !p.as_os_str().is_empty() => p,
        _ => Path::new("."),
    };
    let Ok(entries) = std::fs::read_dir(parent) else {
        return Ok(());
    };
    for entry in entries.flatten() {
        if entry
            .file_name()
            .to_str()
            .is_some_and(|n| n.starts_with(&prefix))
        {
            std::fs::remove_dir_all(entry.path())
                .map_err(|e| format!("cannot remove {}: {e}", entry.path().display()))?;
        }
    }
    Ok(())
}

/// Creates the devnet of `n` validators in `dir`, which must not exist.
pub fn init(dir: &Path, n: usize) -> Result<Devnet, String> {
    if !admits(n) {
        return Err(format!(
            "{n} validators: a devnet has 4, 7, 10, 13, 16 or 19 (n = 3f + 1)"
        ));
    }
    if dir.exists() {
        return Err(format!(
            "{} exists; a devnet is created only in a new directory",
            dir.display()
        ));
    }
    remove_stale_staging(dir)?;
    let staging = staging(dir)?;
    let devnet = stage(&staging, n)?;
    std::fs::rename(&staging, dir)
        .map_err(|e| format!("cannot move the devnet into {}: {e}", dir.display()))?;
    Ok(devnet)
}

/// Everything but the rename: an interrupted init stops here, leaving only `staging`.
pub(crate) fn stage(staging: &Path, n: usize) -> Result<Devnet, String> {
    if staging.exists() {
        std::fs::remove_dir_all(staging)
            .map_err(|e| format!("cannot remove {}: {e}", staging.display()))?;
    }
    // Owner-only, so no other user can read a signer record's key copies, whatever the umask
    // the runtime's storage creates its files under. The rename keeps the mode.
    {
        use std::os::unix::fs::DirBuilderExt as _;
        let mut builder = std::fs::DirBuilder::new();
        builder.mode(0o700);
        for d in [staging.to_path_buf(), staging.join("clients")] {
            builder
                .create(&d)
                .map_err(|e| format!("cannot create {}: {e}", d.display()))?;
        }
    }

    // Each node in its own runtime: provision, export the public key, wait for the genesis,
    // bind, create the stores.
    let mut keys = Vec::with_capacity(n);
    let mut genesis_tx = Vec::with_capacity(n);
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let (key_tx, key_rx) = mpsc::channel();
        let (g_tx, g_rx) = oneshot::channel::<Option<Vec<u8>>>();
        let data = staging.join(format!("node-{i}"));
        nodes.push(std::thread::spawn(move || provision(data, key_tx, g_rx)));
        let key = key_rx
            .recv()
            .map_err(|_| format!("node {i}: provisioning ended early"))??;
        keys.push(key);
        genesis_tx.push(g_tx);
    }
    let genesis = genesis(&keys)?.encode();
    for g in genesis_tx {
        let _ = g.send(Some(genesis.clone()));
    }
    for (i, node) in nodes.into_iter().enumerate() {
        node.join()
            .map_err(|_| format!("node {i}: provisioning panicked"))?
            .map_err(|e| format!("node {i}: {e}"))?;
    }

    let mut clients = Vec::with_capacity(CLIENTS);
    for k in 0..CLIENTS {
        clients.push(draw_client(staging, k)?);
    }
    let devnet = Devnet {
        genesis: "genesis".into(),
        nodes: keys
            .into_iter()
            .enumerate()
            .map(|(i, key)| {
                let i = u16::try_from(i).map_err(|e| e.to_string())?;
                Ok(NodeEntry {
                    key,
                    consensus: CONSENSUS_BASE + i,
                    ingress: INGRESS_BASE + i,
                })
            })
            .collect::<Result<_, String>>()?,
        clients,
    };
    write(&staging.join(&devnet.genesis), &genesis)?;
    write(
        &staging.join(kestrel_node::config::FILE),
        devnet.to_json().as_bytes(),
    )?;
    Ok(devnet)
}

/// One node's provisioning, in its own runtime rooted at `data`.
fn provision(
    data: PathBuf,
    key: mpsc::Sender<Result<ValidatorKey, String>>,
    genesis: oneshot::Receiver<Option<Vec<u8>>>,
) -> Result<(), String> {
    let config = tokio::Config::new().with_storage_directory(&data);
    tokio::Runner::new(config).start(|context| async move {
        let provisioned = kestrel_signer::Record::provision(context.child("node").child("signer"))
            .await
            .map_err(|e| format!("provisioning: {e}"));
        let provisioned = match provisioned {
            Ok(p) => p,
            Err(e) => {
                let _ = key.send(Err(e.clone()));
                return Err(e);
            }
        };
        let _ = key.send(Ok(provisioned.public_key().clone().into()));
        let Ok(Some(genesis)) = genesis.await else {
            return Err("init stopped before the genesis was built".into());
        };
        provisioned
            .bind(chain_id(&genesis).0)
            .await
            .map_err(|e| format!("binding: {e}"))?;
        kestrel_execution::store::Store::create(
            context.child("node"),
            &kestrel_node::run::layout(),
            &genesis,
        )
        .await
        .map(drop)
        .map_err(|e| format!("the stores: {e:?}"))
    })
}

/// The genesis: the committee from the provisioned keys at equal weight, a payout per member,
/// and the test phrase's accounts funded (D1), at the current time.
fn genesis(keys: &[ValidatorKey]) -> Result<Genesis, String> {
    let mut sorted: Vec<&ValidatorKey> = keys.iter().collect();
    sorted.sort();
    let n = u16::try_from(keys.len()).map_err(|e| e.to_string())?;
    let mut record = vec![1];
    record.extend_from_slice(&0u64.to_be_bytes());
    record.extend_from_slice(&1u64.to_be_bytes());
    record.extend_from_slice(&n.to_be_bytes());
    for key in sorted {
        record.extend_from_slice(&Suite::Composite.id().to_be_bytes());
        record.extend_from_slice(key.as_ref());
        record.extend_from_slice(&WEIGHT.to_be_bytes());
    }
    let payouts = (0..keys.len() as u64)
        .map(|i| Address::from_hash(Sha256::hash(&[b"payout", &i.to_be_bytes()]).0))
        .collect();
    let mut accounts = (0..ACCOUNTS)
        .map(|i| {
            Ok(GenesisAccount {
                address: test_account(i)?.address,
                balance: FUNDS,
                keys: None,
            })
        })
        .collect::<Result<Vec<_>, String>>()?;
    accounts.sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
    let time_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|e| format!("the clock: {e}"))?
        .as_millis();
    Ok(Genesis {
        time_ms: u64::try_from(time_ms).map_err(|e| e.to_string())?,
        epoch_length: EPOCH_LENGTH_M1,
        fee_per_byte: 1_000,
        sig_fee: 100_000,
        creation_fee: 30_000_000,
        committee_record: record,
        payouts,
        accounts,
    })
}

/// Client `k`'s fresh key, written to its file (owner-only), and its public key.
fn draw_client(staging: &Path, k: usize) -> Result<ValidatorKey, String> {
    let mut seed = Zeroizing::new([0u8; PRIVATE_KEY_LEN]);
    getrandom::fill(seed.as_mut()).map_err(|e| format!("randomness: {e}"))?;
    let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::ValidatorConsensus)
        .map_err(|e| format!("client {k}: {e:?}"))?;
    write(&client_key_path(staging, k), seed.as_ref())?;
    Ok(key.public_key().into())
}

/// Writes `bytes` to a new file at `path`, readable by its owner only, and syncs it.
fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    use std::io::Write as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("cannot create {}: {e}", path.display()))?;
    file.write_all(bytes)
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", path.display()))
}

#[cfg(test)]
#[path = "devnet_tests.rs"]
mod tests;
