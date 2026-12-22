//! Network D6: a wallet's devnet access moved to another machine.

use std::path::PathBuf;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-move-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A machine (its home) with a devnet of 4 made in it and current, and a second home.
fn machines(root: &Path) -> (PathBuf, PathBuf, PathBuf) {
    let (pc, mac) = (root.join("pc"), root.join("mac"));
    std::fs::create_dir_all(&pc).unwrap();
    std::fs::create_dir_all(&mac).unwrap();
    let dir = root.join("devnet");
    crate::devnet::init(&dir, 4, &[]).unwrap();
    crate::devnet_trust::record(&pc, &dir).unwrap();
    (pc, mac, dir)
}

/// D6: the export holds the genesis, `devnet.json` and client 2's key: nothing else, so no
/// validator key; owner-only.
#[test]
fn wallet_export_holds_no_validator_key() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = scratch("holds");
    let (pc, _, dir) = machines(&root);
    let file = root.join("access");
    export(&pc, &file, 2).unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let v: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let mut fields: Vec<&str> = v.as_object().unwrap().keys().map(String::as_str).collect();
    fields.sort_unstable();
    assert_eq!(
        fields,
        ["client", "devnet", "genesis", "key", "kind", "version"]
    );
    assert_eq!(
        unhex(v["key"].as_str().unwrap()).unwrap(),
        std::fs::read(client_key_path(&dir, 2)).unwrap()
    );
    assert_eq!(
        unhex(v["genesis"].as_str().unwrap()).unwrap(),
        std::fs::read(dir.join(GENESIS)).unwrap()
    );
    // A substituted key file (client 1's bytes as client 3's) is not exported.
    std::fs::copy(client_key_path(&dir, 1), client_key_path(&dir, 3)).unwrap();
    assert!(
        export(&pc, &root.join("swapped"), 3)
            .unwrap_err()
            .contains("not client 3's key")
    );
    // Not over an existing file; not this machine's own client, nor the load client's.
    assert!(export(&pc, &file, 2).is_err());
    for client in [0, 1, CLIENTS] {
        assert!(
            export(&pc, &root.join(format!("c{client}")), client).is_err(),
            "{client}"
        );
    }
    let _ = std::fs::remove_dir_all(&root);
}

/// D6 and X1b: the import becomes the current devnet with client 2, whose key it locks.
#[test]
fn wallet_import_writes_selector() {
    let root = scratch("selector");
    let (pc, mac, dir) = machines(&root);
    let file = root.join("access");
    export(&pc, &file, 2).unwrap();
    let there = root.join("imported");
    assert!(matches!(
        import(&mac, &file, &there).unwrap(),
        Imported::Wallet(2)
    ));
    let selected = crate::devnet_trust::select(&mac).unwrap();
    assert_eq!(selected.client_index, 2);
    assert_eq!(selected.genesis, std::fs::read(dir.join(GENESIS)).unwrap());
    assert_eq!(selected.dir, std::fs::canonicalize(&there).unwrap());
    // Both machines' wallets run at once: different client keys.
    let here = crate::devnet_trust::select(&pc).unwrap();
    assert_eq!(here.client_index, 1);
    // A third home naming the same imported client waits its turn (X1e on client 2's key).
    let third = root.join("third");
    std::fs::create_dir(&third).unwrap();
    crate::devnet_trust::record_client(&third, &there, 2).unwrap();
    assert!(crate::devnet_trust::select(&third).is_err_and(|e| e.contains("Another wallet")));
    drop((selected, here));
    // From a client-2 machine: client 3 only, never 1 (D6).
    assert!(export(&mac, &root.join("to-1"), 1).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

/// D6: the directory must not exist.
#[test]
fn import_refuses_existing_dir() {
    let root = scratch("exists");
    let (pc, mac, _) = machines(&root);
    let file = root.join("access");
    export(&pc, &file, 2).unwrap();
    let there = root.join("there");
    std::fs::create_dir(&there).unwrap();
    assert!(import(&mac, &file, &there).is_err());
    assert!(
        crate::devnet_trust::select(&mac).is_err(),
        "no selector written"
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// D6: a tampered or foreign archive is refused before anything is created.
#[test]
fn import_refuses_a_bad_archive() {
    let root = scratch("bad");
    let (pc, mac, dir) = machines(&root);
    let file = root.join("access");
    export(&pc, &file, 2).unwrap();
    let good: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let client_1 = hex(&std::fs::read(client_key_path(&dir, 1)).unwrap());
    let cases: Vec<(&str, Value)> = vec![
        ("kind", {
            let mut v = good.clone();
            v["kind"] = "other".into();
            v
        }),
        ("client", {
            let mut v = good.clone();
            v["client"] = 0.into();
            v
        }),
        ("unlisted key", {
            let mut v = good.clone();
            v["key"] = client_1.into();
            v
        }),
        ("genesis", {
            let mut v = good.clone();
            v["genesis"] = "00".into();
            v
        }),
        ("devnet", {
            let mut v = good.clone();
            v["devnet"] = "{}".into();
            v
        }),
    ];
    for (name, bad) in cases {
        let path = root.join(format!("bad-{}", name.replace(' ', "-")));
        std::fs::write(&path, bad.to_string()).unwrap();
        let there = root.join(format!("into-{}", name.replace(' ', "-")));
        assert!(import(&mac, &path, &there).is_err(), "{name}");
        assert!(!there.exists(), "{name}: nothing created");
    }
    let big = root.join("big");
    std::fs::write(&big, vec![b' '; usize::try_from(ARCHIVE_MAX).unwrap() + 1]).unwrap();
    assert!(
        import(&mac, &big, &root.join("into-big"))
            .unwrap_err()
            .contains("too large")
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// D6: a directory still holding `import-unfinished` is refused by every loader.
#[test]
fn interrupted_import_is_refused() {
    let root = scratch("interrupted");
    let (pc, mac, _) = machines(&root);
    let file = root.join("access");
    export(&pc, &file, 2).unwrap();
    let there = root.join("there");
    import(&mac, &file, &there).unwrap();
    std::fs::write(there.join(IMPORTING), b"").unwrap();
    assert!(
        Devnet::load(&there, true)
            .unwrap_err()
            .contains("unfinished devnet import")
    );
    assert!(crate::devnet_trust::select(&mac).is_err());
    let _ = std::fs::remove_dir_all(&root);
}
