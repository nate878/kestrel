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

/// The genesis file's name in a devnet directory; the wallet reads only this one (X1b).
pub const GENESIS: &str = "genesis";
/// The published test phrase (crypto vectors `kdf.json`): the devnet's accounts, so test
/// balances are reproducible (D1). Never a validator's key.
pub const TEST_PHRASE: &str = "abandon abandon abandon abandon abandon abandon abandon abandon \
     abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon \
     abandon abandon abandon abandon art";
/// The test phrase's accounts funded at genesis: account 0 is the wallets' (9c), 1–64 the
/// load client's, 65 the faucet's (network D7).
pub const ACCOUNTS: u32 = 66;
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
    client_key_from(&bytes, &path)
}

/// A client key from the bytes of its file at `path` (named in errors).
pub fn client_key_from(bytes: &[u8], path: &Path) -> Result<CompositeSigningKey, String> {
    let seed: &[u8; PRIVATE_KEY_LEN] = bytes
        .try_into()
        .map_err(|_| format!("{} does not hold a key", path.display()))?;
    CompositeSigningKey::from_bytes(seed, CompositePurpose::ValidatorConsensus)
        .map_err(|e| format!("{} does not hold a key: {e:?}", path.display()))
}

/// Creates the devnet of `n` validators in `dir`, which must not exist.
/// Each node's host (`None`: loopback) and consensus port; its ingress port is the next one
/// (network D1). Without `hosts`, loopback at the fixed bases. Checked before anything is
/// created: one `host:port` per node, an IPv4 address, ports 1 to 65,534, no overlapping
/// pair on one host, and (in a build without the `devnet` feature) loopback only.
pub fn endpoints(n: usize, hosts: &[String]) -> Result<Vec<(Option<String>, u16, u16)>, String> {
    use kestrel_node::config::{is_loopback, valid_host};
    if hosts.is_empty() {
        return (0..n)
            .map(|i| {
                let i = u16::try_from(i).map_err(|e| e.to_string())?;
                Ok((None, CONSENSUS_BASE + i, INGRESS_BASE + i))
            })
            .collect();
    }
    if hosts.len() != n {
        return Err(format!(
            "{} --host given for {n} validators: give one host:port per node, in order",
            hosts.len()
        ));
    }
    let mut out: Vec<(Option<String>, u16, u16)> = Vec::with_capacity(n);
    for typed in hosts {
        let (host, port) = typed
            .rsplit_once(':')
            .ok_or_else(|| format!("{typed}: give host:port, such as pc.example:30000"))?;
        let port: u16 = port
            .parse()
            .ok()
            .filter(|p| (1..=65_534).contains(p))
            .ok_or_else(|| {
                format!("{typed}: the port must be 1 to 65534 (the next one is its ingress)")
            })?;
        if !valid_host(host) {
            return Err(format!(
                "{typed}: the host must be an IPv4 address (127.0.0.1 for loopback); host names are not supported yet"
            ));
        }
        if !crate::output::devnet() && !is_loopback(Some(host)) {
            return Err(format!(
                "{typed}: only a devnet build runs a devnet beyond this computer (scripts/install.sh builds one)"
            ));
        }
        for (other, p, _) in &out {
            if other.as_deref() == Some(host) && port.abs_diff(*p) < 2 {
                return Err(format!(
                    "{typed}: overlaps another node's ports on {host} (each node uses its port and the next)"
                ));
            }
        }
        out.push((Some(host.to_string()), port, port + 1));
    }
    Ok(out)
}

pub fn init(dir: &Path, n: usize, hosts: &[String]) -> Result<Devnet, String> {
    if !admits(n) {
        return Err(format!(
            "{n} validators: a devnet has 4, 7, 10, 13, 16 or 19 (n = 3f + 1)"
        ));
    }
    let endpoints = endpoints(n, hosts)?;
    begin(dir)?;
    let devnet = stage(dir, n, endpoints)?;
    let marker = dir.join(kestrel_node::config::UNFINISHED);
    std::fs::remove_file(&marker)
        .and_then(|()| sync_dir(dir))
        .map_err(|e| format!("cannot remove {}: {e}", marker.display()))?;
    Ok(devnet)
}

/// Creates `dir` with one exclusive, owner-only `mkdir`, so a second init of it is refused and
/// no other user can read a signer record's key copies, whatever the umask the runtime's
/// storage creates its files under. Then writes the unfinished marker, durably, before anything
/// else: until init removes it, nothing loads the directory (network D1, D2).
pub(crate) fn begin(dir: &Path) -> Result<(), String> {
    use std::os::unix::fs::DirBuilderExt as _;
    let mut builder = std::fs::DirBuilder::new();
    builder.mode(0o700);
    builder.create(dir).map_err(|e| match e.kind() {
        std::io::ErrorKind::AlreadyExists => format!(
            "{} exists; a devnet is created only in a new directory (remove an unfinished one by hand)",
            dir.display()
        ),
        _ => format!("cannot create {}: {e}", dir.display()),
    })?;
    write(&dir.join(kestrel_node::config::UNFINISHED), &[])?;
    sync_dir(dir).map_err(|e| format!("cannot sync {}: {e}", dir.display()))?;
    let clients = dir.join("clients");
    builder
        .create(&clients)
        .map_err(|e| format!("cannot create {}: {e}", clients.display()))
}

fn sync_dir(dir: &Path) -> std::io::Result<()> {
    std::fs::File::open(dir)?.sync_all()
}

/// Everything after `begin` but removing the marker: an interrupted init stops here.
pub(crate) fn stage(
    dir: &Path,
    n: usize,
    endpoints: Vec<(Option<String>, u16, u16)>,
) -> Result<Devnet, String> {
    // Each node in its own runtime: provision, export the public key, wait for the genesis,
    // bind, create the stores.
    let mut keys = Vec::with_capacity(n);
    let mut genesis_tx = Vec::with_capacity(n);
    let mut nodes = Vec::with_capacity(n);
    for i in 0..n {
        let (key_tx, key_rx) = mpsc::channel();
        let (g_tx, g_rx) = oneshot::channel::<Option<Vec<u8>>>();
        let data = dir.join(format!("node-{i}"));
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
        clients.push(draw_client(dir, k)?);
    }
    let devnet = Devnet {
        genesis: GENESIS.into(),
        nodes: keys
            .into_iter()
            .zip(endpoints)
            .map(|(key, (host, consensus, ingress))| NodeEntry {
                key,
                host,
                consensus,
                ingress,
            })
            .collect(),
        clients,
    };
    write(&dir.join(&devnet.genesis), &genesis)?;
    write(
        &dir.join(kestrel_node::config::FILE),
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
fn draw_client(dir: &Path, k: usize) -> Result<ValidatorKey, String> {
    let mut seed = Zeroizing::new([0u8; PRIVATE_KEY_LEN]);
    getrandom::fill(seed.as_mut()).map_err(|e| format!("randomness: {e}"))?;
    let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::ValidatorConsensus)
        .map_err(|e| format!("client {k}: {e:?}"))?;
    write(&client_key_path(dir, k), seed.as_ref())?;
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
