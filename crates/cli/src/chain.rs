//! What a wallet command trusts and whom it asks (wallet-trust X1, X1a, X1b).
//!
//! A devnet build takes both from the machine's current devnet (`devnet_trust`); any other
//! build pins no chain yet, so the commands that need one refuse.

use commonware_p2p::Address;
use std::fs::File;
use std::path::Path;

use commonware_runtime::{Runner as _, Supervisor as _, tokio};
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::composite::CompositeSigningKey;
use kestrel_execution::ledger::execute::Params;
use kestrel_wallet::anchor::Pins;

/// One command's chain: the pins, derived once from the genesis it read once, and the nodes
/// it may ask, which choose only whom to ask (X1b).
pub struct Chain {
    pub pins: Pins,
    pub params: Params,
    /// Each node's key and ingress address (an IP address, or a name CW resolves at each dial),
    /// in the devnet's order.
    pub nodes: Vec<(ValidatorKey, Address)>,
    /// Each of `nodes`' number in the devnet (`--node <i>` keeps one).
    pub numbers: Vec<usize>,
    /// Whether the nodes may be beyond loopback (network D1: a devnet build's public devnet).
    pub public: bool,
    /// The wallets' client key, the command's ingress identity (network D1); taken by the
    /// session that uses it.
    pub client: Option<CompositeSigningKey>,
    /// The genesis's funded accounts, from the genesis file read once (the faucet's check, D7).
    #[cfg(feature = "devnet")]
    pub funded: Vec<kestrel_crypto::address::Address>,
    /// Held until the command ends (X1e).
    pub _lock: File,
}

/// The chain of a devnet build: the current devnet's (X1a). `node` limits the nodes asked to
/// that one (`--node <i>`, X1b).
#[cfg(feature = "devnet")]
pub fn select(home: &Path, node: Option<usize>) -> Result<Chain, String> {
    let selected = crate::devnet_trust::select(home)?;
    let mut nodes: Vec<(ValidatorKey, Address)> = selected
        .devnet
        .ingress_addresses()
        .map_err(|e| format!("The current devnet: {e}."))?;
    let public = selected.devnet.public();
    if let Some(i) = node {
        if i >= nodes.len() {
            return Err(format!(
                "The devnet has nodes 0 to {}; there is no node {i}.",
                nodes.len().saturating_sub(1)
            ));
        }
        nodes = vec![nodes.swap_remove(i)];
    }
    let numbers = match node {
        Some(i) => vec![i],
        None => (0..nodes.len()).collect(),
    };
    let (pins, params) = pins(&selected.genesis)?;
    let funded = kestrel_protocol::genesis::Genesis::decode(&selected.genesis)
        .map_err(|e| format!("The devnet's genesis is not valid: {e:?}."))?
        .accounts
        .iter()
        .map(|a| a.address)
        .collect();
    Ok(Chain {
        funded,
        pins,
        params,
        nodes,
        numbers,
        public,
        client: Some(selected.client),
        _lock: selected.lock,
    })
}

/// A build without the `devnet` feature pins no chain: it never reads `~/.kestrel/devnet`.
#[cfg(not(feature = "devnet"))]
pub fn select(_home: &Path, _node: Option<usize>) -> Result<Chain, String> {
    Err("This build has no chain to use yet: the testnet comes with a later release.".into())
}

/// The pins for a genesis body: its `chain_id` and committee, and its genesis header, derived
/// as a node derives it (protocol P5): stores created from the body in a fresh temporary
/// directory, removed afterwards.
#[cfg_attr(not(feature = "devnet"), allow(dead_code))]
pub fn pins(genesis: &[u8]) -> Result<(Pins, Params), String> {
    use kestrel_execution::ledger::validity::Chain as Rules;
    let params = *Rules::of(genesis)
        .map_err(|e| format!("The devnet's genesis is not valid: {e:?}."))?
        .params();
    let dir = scratch()?;
    let config = tokio::Config::new().with_storage_directory(&dir);
    let body = genesis.to_vec();
    let header = tokio::Runner::new(config).start(|context| async move {
        let store = kestrel_execution::store::Store::create(
            context.child("genesis"),
            &kestrel_node::run::layout(),
            &body,
        )
        .await
        .map_err(|e| format!("{e:?}"))?;
        store
            .retained(0)
            .await
            .map_err(|e| format!("{e:?}"))?
            .map(|r| r.header)
            .ok_or_else(|| "no genesis block".to_string())
    });
    let _ = std::fs::remove_dir_all(&dir);
    let header = header.map_err(|e| format!("Cannot derive the genesis header: {e}."))?;
    let pins = Pins::new(genesis, &header)
        .map_err(|e| format!("The devnet's genesis is not valid: {e:?}."))?;
    Ok((pins, params))
}

/// A new owner-only directory under the system's temporary directory.
fn scratch() -> Result<std::path::PathBuf, String> {
    use std::os::unix::fs::DirBuilderExt as _;
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.subsec_nanos())
        .unwrap_or(0);
    let dir = std::env::temp_dir().join(format!("kestrel-genesis-{}-{nanos}", std::process::id()));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(&dir)
        .map_err(|e| format!("Cannot create {}: {e}.", dir.display()))?;
    Ok(dir)
}
