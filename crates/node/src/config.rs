//! The devnet's configuration, `devnet.json` (network D1, PS2; decision 0054, D-3): the genesis
//! file's name, each node's public key, host and ports, and the client keys. A node without a
//! host is on loopback. Only a devnet build loads a host that is not a literal loopback address
//! (`Devnet::load`'s `public`).
//!
//! ```json
//! { "genesis": "genesis",
//!   "nodes": [ { "key": "<hex>", "host": "pc.example", "consensus": 30000, "ingress": 30001 } ],
//!   "clients": [ "<hex>" ] }
//! ```

use std::net::{Ipv4Addr, SocketAddr};

use commonware_p2p::Address;
use std::path::{Path, PathBuf};

use kestrel_consensus::key::ValidatorKey;
use serde_json::{Value, json};

use crate::net::Peers;

/// The file `kestrel devnet init` writes first and removes last: a devnet directory holding it is
/// unfinished, and nothing loads it (network D1, D2).
pub const UNFINISHED: &str = "init-unfinished";
/// The marker an import writes first and removes last (network D6): nothing loads a directory
/// holding it.
pub const IMPORTING: &str = "import-unfinished";
/// The marker `kestrel devnet export <i>` leaves in a moved validator's directory (network D6;
/// owner, P-8 (a)): that node never starts here again.
pub const MOVED: &str = "moved";

/// The configuration's file name in a devnet directory.
pub const FILE: &str = "devnet.json";

/// One node's entry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct NodeEntry {
    pub key: ValidatorKey,
    /// An IPv4 address; `None` is loopback.
    pub host: Option<String>,
    pub consensus: u16,
    pub ingress: u16,
}

/// Whether `host` is an IPv4 address (of loopback, only `127.0.0.1`, where a loopback node
/// listens). DNS names are not accepted: Commonware's resolver bounds neither its answers nor
/// its lookups still running after a dial times out (Codex M2-1a round 2; network input rule),
/// so a name waits for the owner (decision 0054).
pub fn valid_host(host: &str) -> bool {
    host.parse::<Ipv4Addr>()
        .is_ok_and(|ip| !ip.is_loopback() || ip == Ipv4Addr::LOCALHOST)
}

/// Whether `host` (none: loopback) is the loopback address.
pub fn is_loopback(host: Option<&str>) -> bool {
    host.is_none_or(|h| h.parse::<Ipv4Addr>().is_ok_and(|ip| ip.is_loopback()))
}

/// What a peer dials for `host` at `port` (network D1): loopback without a host, else the
/// IPv4 address. Nothing is resolved.
pub fn dial(host: Option<&str>, port: u16) -> Result<Address, String> {
    let ip = match host {
        None => Ipv4Addr::LOCALHOST,
        Some(h) => h
            .parse::<Ipv4Addr>()
            .map_err(|_| format!("{h:.64} is not an IPv4 address"))?,
    };
    Ok(Address::Symmetric(SocketAddr::from((ip, port))))
}

/// An address as a person reads it: `ip:port`.
pub fn shown(address: &Address) -> String {
    match address {
        Address::Symmetric(a) => a.to_string(),
        other => format!("{:?}", other.ingress()),
    }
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
    /// Reads `dir/devnet.json`. Only with `public` (a devnet build) may a host be other than a
    /// literal loopback address (network D1; decision 0054).
    pub fn load(dir: &Path, public: bool) -> Result<Self, String> {
        let path = dir.join(FILE);
        let text = std::fs::read_to_string(&path)
            .map_err(|e| format!("cannot read {}: {e}", path.display()))?;
        // Checked after the read: init writes the configuration after the marker and removes the
        // marker last, so a configuration read with no marker present after it is complete.
        for (marker, what) in [(UNFINISHED, "init"), (IMPORTING, "import")] {
            match std::fs::symlink_metadata(dir.join(marker)) {
                Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
                Ok(_) => {
                    return Err(format!(
                        "{} is an unfinished devnet {what}: remove it and run {what} again",
                        dir.display()
                    ));
                }
                Err(e) => return Err(format!("cannot check {}: {e}", dir.display())),
            }
        }
        let devnet = Self::parse(&text)?;
        devnet.check(public)?;
        Ok(devnet)
    }

    /// Network D1's boundary: without `public`, every host is a literal loopback address.
    pub fn check(&self, public: bool) -> Result<(), String> {
        match self.nodes.iter().find(|n| !is_loopback(n.host.as_deref())) {
            Some(n) if !public => Err(format!(
                "node host {} is not loopback: only a devnet build runs a devnet beyond this computer",
                n.host.as_deref().unwrap_or_default()
            )),
            _ => Ok(()),
        }
    }

    /// Whether any node is beyond loopback: the networks then listen on all interfaces and
    /// authenticate peers by key alone (CW's IP check off; network D1).
    pub fn public(&self) -> bool {
        self.nodes.iter().any(|n| !is_loopback(n.host.as_deref()))
    }

    /// Each node's key and ingress address, for a client.
    pub fn ingress_addresses(&self) -> Result<Vec<(ValidatorKey, Address)>, String> {
        self.nodes
            .iter()
            .map(|n| Ok((n.key.clone(), dial(n.host.as_deref(), n.ingress)?)))
            .collect()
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
                let host = match &n["host"] {
                    Value::Null => None,
                    v => {
                        let h = v.as_str().ok_or("a host is not a string")?;
                        if !valid_host(h) {
                            return Err(format!(
                                "{h:.64} is not an IPv4 address (127.0.0.1 for loopback)"
                            ));
                        }
                        Some(h.to_string())
                    }
                };
                let entry = NodeEntry {
                    key: key(&n["key"])?,
                    host,
                    consensus: port(&n["consensus"], "consensus")?,
                    ingress: port(&n["ingress"], "ingress")?,
                };
                // A node with a host uses its port and the next (network D1), as init writes.
                if entry.host.is_some() && entry.consensus.checked_add(1) != Some(entry.ingress) {
                    return Err(
                        "a node with a host has its ingress at its consensus port + 1".into(),
                    );
                }
                Ok(entry)
            })
            .collect::<Result<Vec<_>, String>>()?;
        // No two listeners share a port on one host (no host: loopback).
        let mut ports: Vec<(&str, u16)> = nodes
            .iter()
            .flat_map(|n| {
                let host = n.host.as_deref().unwrap_or("127.0.0.1");
                [(host, n.consensus), (host, n.ingress)]
            })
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
            .map(|n| match &n.host {
                None => json!({ "key": hex(n.key.as_ref()), "consensus": n.consensus, "ingress": n.ingress }),
                Some(h) => json!({ "key": hex(n.key.as_ref()), "host": h, "consensus": n.consensus, "ingress": n.ingress }),
            })
            .collect();
        let clients: Vec<String> = self.clients.iter().map(|c| hex(c.as_ref())).collect();
        let v = json!({ "genesis": self.genesis, "nodes": nodes, "clients": clients });
        serde_json::to_string_pretty(&v).unwrap_or_default()
    }

    /// Node `index` of the devnet in `dir`: its storage directory `dir/node-<index>`, the
    /// genesis, and both networks' peers. On a public devnet every node listens on all
    /// interfaces, as its IP check is off (one decision, `public`).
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
        if std::fs::symlink_metadata(data.join(MOVED)).is_ok() {
            return Err(format!(
                "node {index} was moved to another machine (kestrel devnet export): it never starts here again"
            ));
        }
        let genesis = read_plain_file(&dir.join(&self.genesis))?;
        let consensus = self
            .nodes
            .iter()
            .map(|n| Ok((n.key.clone(), dial(n.host.as_deref(), n.consensus)?)))
            .collect::<Result<Vec<_>, String>>()?;
        let public = self.public();
        let listen = |port| {
            if public {
                SocketAddr::from(([0, 0, 0, 0], port))
            } else {
                loopback(port)
            }
        };
        let my_ingress = dial(me.host.as_deref(), me.ingress)?;
        Ok(Node {
            index,
            data,
            genesis,
            key: me.key.clone(),
            consensus: Peers {
                listen: listen(me.consensus),
                primary: consensus,
                secondary: Vec::new(),
                public,
            },
            // Validators do not meet on the ingress network: only clients dial in.
            ingress: Peers {
                listen: listen(me.ingress),
                primary: vec![(me.key.clone(), my_ingress)],
                secondary: self.clients.clone(),
                public,
            },
        })
    }
}

#[cfg(test)]
#[path = "config_tests.rs"]
mod tests;
