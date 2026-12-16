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
                consensus: 30_000 + u16::from(i),
                ingress: 31_000 + u16::from(i),
            })
            .collect(),
        clients: (0..4).map(|i| public(i + 11)).collect(),
    }
}

#[test]
fn devnet_config_loopback_only() {
    let dir = std::env::temp_dir().join(format!("kestrel-config-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("genesis"), b"a genesis body").unwrap();
    let devnet = devnet();
    std::fs::write(dir.join(FILE), devnet.to_json()).unwrap();
    let loaded = Devnet::load(&dir).unwrap();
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
        assert!(peers.primary.iter().all(|(_, a)| a.ip().is_loopback()));
    }
    assert_eq!(node.consensus.primary.len(), 4);
    assert_eq!(node.ingress.primary, vec![(public(3), loopback(31_002))]);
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
