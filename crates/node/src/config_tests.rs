//! Network D1, PS2: the devnet's configuration and its loopback addresses.

use super::*;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};

fn public(seed: u8) -> ValidatorKey {
    CompositeSigningKey::from_bytes(&[seed; 64], CompositePurpose::ValidatorConsensus)
        .unwrap()
        .public_key()
        .into()
}

fn devnet() -> Devnet {
    Devnet {
        genesis: "genesis".into(),
        nodes: (0..4)
            .map(|i| NodeEntry {
                key: public(i + 1),
                host: None,
                consensus: 30_000 + u16::from(i),
                ingress: 31_000 + u16::from(i),
            })
            .collect(),
        clients: (0..4).map(|i| public(i + 11)).collect(),
    }
}

#[test]
fn release_build_refuses_public_address() {
    loopback_devnet_loads();
    let mut public = devnet();
    public.nodes[3].host = Some("203.0.113.7".into());
    assert!(public.check(false).err().unwrap().contains("not loopback"));
    assert!(public.check(true).is_ok());
    // A literal loopback host is loopback.
    let mut local = devnet();
    local.nodes[0].host = Some("127.0.0.1".into());
    assert!(local.check(false).is_ok() && !local.public());
}

fn loopback_devnet_loads() {
    let dir = std::env::temp_dir().join(format!("kestrel-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("genesis"), b"a genesis body").unwrap();
    let devnet = devnet();
    std::fs::write(dir.join(FILE), devnet.to_json()).unwrap();
    let loaded = Devnet::load(&dir, false).unwrap();
    assert_eq!(loaded, devnet);
    // A node whose directory is missing is refused, so the runtime never creates one (Codex
    // round 3).
    assert!(loaded.node(&dir, 2).err().unwrap().contains("node-2"));
    std::fs::create_dir(dir.join("node-0")).unwrap();
    std::fs::create_dir(dir.join("node-2")).unwrap();
    let node = loaded.node(&dir, 2).unwrap();
    assert_eq!(node.key, public(3));
    assert_eq!(node.data, dir.join("node-2"));
    for peers in [&node.consensus, &node.ingress] {
        assert!(peers.listen.ip().is_loopback());
        assert!(
            peers
                .primary
                .iter()
                .all(|(_, a)| a.egress_ip().is_loopback())
        );
    }
    assert_eq!(node.consensus.primary.len(), 4);
    assert_eq!(
        node.ingress.primary,
        vec![(public(3), loopback(31_002).into())]
    );
    assert_eq!(node.ingress.secondary.len(), 4);
    assert!(node.consensus.secondary.is_empty());
    assert!(loaded.node(&dir, 4).is_err());
    // Nothing names a host; a genesis outside the directory is refused.
    let outside = devnet
        .to_json()
        .replace("\"genesis\": \"genesis\"", "\"genesis\": \"../genesis\"");
    assert!(Devnet::parse(&outside).is_err());
    let no_port = devnet.to_json().replace("30000", "0");
    assert!(Devnet::parse(&no_port).is_err());
    // A genesis that is a link, even to a file inside the directory, is refused.
    #[cfg(unix)]
    {
        std::fs::rename(dir.join("genesis"), dir.join("body")).unwrap();
        std::os::unix::fs::symlink(dir.join("body"), dir.join("genesis")).unwrap();
        assert!(loaded.node(&dir, 0).is_err());
        // So is a node directory that is a link.
        std::fs::rename(dir.join("body"), dir.join("genesis")).unwrap();
        std::fs::remove_dir(dir.join("node-0")).unwrap();
        std::os::unix::fs::symlink(dir.join("node-2"), dir.join("node-0")).unwrap();
        assert!(loaded.node(&dir, 0).is_err());
        assert!(loaded.node(&dir, 2).is_ok());
    }
    std::fs::remove_dir_all(&dir).unwrap();
}

/// Every configured port is distinct: two listeners on one port would fail inside CW.
#[test]
fn duplicate_ports_refused() {
    let mut devnet = devnet();
    devnet.nodes[1].ingress = devnet.nodes[1].consensus;
    assert!(Devnet::parse(&devnet.to_json()).is_err());
    let mut devnet = self::devnet();
    devnet.nodes[2].consensus = devnet.nodes[0].consensus;
    assert!(Devnet::parse(&devnet.to_json()).is_err());
}

/// Hosts are kept per node, in order, and round-trip through `devnet.json`; ports may repeat on
/// different hosts, never on one.
#[test]
fn devnet_hosts_in_node_order() {
    let mut devnet = devnet();
    for (i, n) in devnet.nodes.iter_mut().enumerate() {
        n.host = Some(if i < 3 {
            "pc.example".into()
        } else {
            "203.0.113.7".into()
        });
        n.consensus = 30_000 + 2 * u16::try_from(i % 3).unwrap();
        n.ingress = n.consensus + 1;
    }
    let parsed = Devnet::parse(&devnet.to_json()).unwrap();
    assert_eq!(parsed, devnet);
    assert!(parsed.public());
    let mut clash = devnet.clone();
    clash.nodes[1].consensus = clash.nodes[0].ingress;
    assert!(Devnet::parse(&clash.to_json()).is_err());
    for bad in ["", "-x", "a b", "a/b", "[::1]"] {
        assert!(!valid_host(bad), "{bad:?}");
    }
    assert!(valid_host("my-pc.example.org") && valid_host("192.168.1.20"));
    // Only 127.0.0.1 among loopback literals (where a loopback node listens); names in lower
    // case, with valid labels (Codex M2-1a).
    for bad in ["127.0.0.2", "PC.example", "a..b", "a-.example"] {
        assert!(!valid_host(bad), "{bad:?}");
    }
    assert_eq!(
        shown(&dial(Some("192.168.1.20"), 30_000).unwrap()),
        "192.168.1.20:30000"
    );
    assert_eq!(dial(None, 30_000).unwrap(), loopback(30_000).into());
    // A name is dialed as a name: Commonware resolves it at each dial.
    let named = dial(Some("pc.example"), 30_000).unwrap();
    assert!(matches!(named.ingress(), Ingress::Dns { .. }));
    assert_eq!(shown(&named), "pc.example:30000");
}
