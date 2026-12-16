//! The devnet's configuration, `devnet.json` (network D1, PS2; decision 0054, D-3): the genesis
//! file's name, each node's public key and loopback ports, and the client keys. It holds ports
//! only, so every address is loopback by construction.
//!
//! ```json
//! { "genesis": "genesis",
//!   "nodes": [ { "key": "<hex>", "consensus": 30000, "ingress": 31000 } ],
//!   "clients": [ "<hex>" ] }
//! ```

use std::net::SocketAddr;
use std::path::{Path, PathBuf};

use kestrel_consensus::key::ValidatorKey;
use serde_json::{Value, json};

use crate::net::Peers;

/// The file `kestrel devnet init` writes first and removes last: a devnet directory holding it is
/// unfinished, and nothing loads it (network D1, D2).
pub const UNFINISHED: &str = "init-unfinished";

/// The configuration's file name in a devnet directory.
pub const FILE: &str = "devnet.json";

/// One node's entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeEntry {
    pub key: ValidatorKey,
    pub consensus: u16,
    pub ingress: u16,
}

/// The whole devnet.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Devnet {
    /// The genesis file's name, inside the devnet directory.
    pub genesis: String,
    pub nodes: Vec<NodeEntry>,
    /// Client 0 is the load client's; 1–3 are the wallets' (decision 0054, D-3).
    pub clients: Vec<ValidatorKey>,
}

/// What node `index` runs with.
pub struct Node {
    pub index: usize,
    /// Its storage directory.
    pub data: PathBuf,
    pub genesis: Vec<u8>,
    pub key: ValidatorKey,
    pub consensus: Peers,
    pub ingress: Peers,
}

/// A loopback address at `port`.
pub fn loopback(port: u16) -> SocketAddr {
    SocketAddr::from(([127, 0, 0, 1], port))
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub fn from_hex(s: &str) -> Result<Vec<u8>, String> {
    if !s.len().is_multiple_of(2) || !s.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(format!("not hex: {s:.16}…"));
    }
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).map_err(|e| e.to_string()))
        .collect()
}

fn key(v: &Value) -> Result<ValidatorKey, String> {
    let s = v.as_str().ok_or("a key is not a string")?;
    ValidatorKey::from_bytes(&from_hex(s)?).map_err(|e| format!("a key does not decode: {e:?}"))
}

fn port(v: &Value, what: &str) -> Result<u16, String> {
    v.as_u64()
        .and_then(|p| u16::try_from(p).ok())
        .filter(|p| *p != 0)
        .ok_or_else(|| format!("{what} is not a port"))
}

/// Reads the regular file at `path`, never through a link: it is opened once, without
/// following one, and checked on that descriptor.
pub fn read_plain_file(path: &Path) -> Result<Vec<u8>, String> {
    use std::io::Read as _;
    use std::os::unix::fs::OpenOptionsExt as _;
    let mut file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(path)
        .map_err(|e| format!("cannot read {} (a link is refused): {e}", path.display()))?;
    let kind = file
        .metadata()
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    if !kind.is_file() {
        return Err(format!("{} is not a regular file", path.display()));
    }
    let mut bytes = Vec::new();
    file.read_to_end(&mut bytes)
        .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
    Ok(bytes)
}

impl Devnet {
    /// Reads `dir/devnet.json`.
    pub fn load(dir: &Path) -> Result<Self, String> {
        let path = dir.join(FILE);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        // Checked after the read: init writes the configuration after the marker and removes the
        // marker last, so a configuration read with no marker present after it is complete.
        match std::fs::symlink_metadata(dir.join(UNFINISHED)) {
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Ok(_) => {
                return Err(format!(
                    "{} is an unfinished devnet init: remove it and run init again",
                    dir.display()
                ));
            }
            Err(e) => return Err(format!("cannot check {}: {e}", dir.display())),
        }
        Self::parse(&text)
    }

    pub fn parse(text: &str) -> Result<Self, String> {
        let v: Value = serde_json::from_str(text).map_err(|e| format!("{FILE}: {e}"))?;
        let genesis = v["genesis"].as_str().ok_or("no genesis file name")?;
        if genesis.is_empty() || genesis.contains(['/', '\\']) || genesis.starts_with('.') {
            return Err(
                "the genesis file name must be a plain name in the devnet directory".into(),
            );
        }
        let nodes = v["nodes"]
            .as_array()
            .ok_or("no nodes")?
            .iter()
            .map(|n| {
                Ok(NodeEntry {
                    key: key(&n["key"])?,
                    consensus: port(&n["consensus"], "consensus")?,
                    ingress: port(&n["ingress"], "ingress")?,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        let mut ports: Vec<u16> = nodes
            .iter()
            .flat_map(|n| [n.consensus, n.ingress])
            .collect();
        ports.sort_unstable();
        if ports.windows(2).any(|w| w[0] == w[1]) {
            return Err("two listeners share a port".into());
        }
        let clients = v["clients"]
            .as_array()
            .ok_or("no clients")?
            .iter()
            .map(key)
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            genesis: genesis.into(),
            nodes,
            clients,
        })
    }

    pub fn to_json(&self) -> String {
        let nodes: Vec<Value> = self
            .nodes
            .iter()
            .map(|n| json!({ "key": hex(n.key.as_ref()), "consensus": n.consensus, "ingress": n.ingress }))
            .collect();
        let clients: Vec<String> = self.clients.iter().map(|c| hex(c.as_ref())).collect();
        let v = json!({ "genesis": self.genesis, "nodes": nodes, "clients": clients });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    /// Node `index` of the devnet in `dir`: its storage directory `dir/node-<index>`, the
    /// genesis, and both networks' peers on loopback.
    pub fn node(&self, dir: &Path, index: usize) -> Result<Node, String> {
        let me = self
            .nodes
            .get(index)
            .ok_or_else(|| format!("the devnet has no node {index}"))?;
        let data = dir.join(format!("node-{index}"));
        // The runtime would create a missing storage directory: a node runs only from the one
        // init provisioned (network D2).
        match std::fs::symlink_metadata(&data) {
            Ok(kind) if kind.is_dir() => {}
            Ok(_) => return Err(format!("{} is not a directory", data.display())),
            Err(e) => return Err(format!("cannot open {}: {e}", data.display())),
        }
        let genesis = read_plain_file(&dir.join(&self.genesis))?;
        let consensus = self
            .nodes
            .iter()
            .map(|n| (n.key.clone(), loopback(n.consensus)))
            .collect();
        Ok(Node {
            index,
            data,
            genesis,
            key: me.key.clone(),
            consensus: Peers {
                listen: loopback(me.consensus),
                primary: consensus,
                secondary: Vec::new(),
            },
            // Validators do not meet on the ingress network: only clients dial in.
            ingress: Peers {
                listen: loopback(me.ingress),
                primary: vec![(me.key.clone(), loopback(me.ingress))],
                secondary: self.clients.clone(),
            },
        })
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
