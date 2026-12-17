//! Network D6 (owner, P-8 (a)): a never-started validator moved to another machine once.

use std::path::PathBuf;

use super::*;

fn scratch(name: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kestrel-move-node-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

/// A home with a devnet of 4 current in it: nodes 0–2 on loopback, node 3 at another machine.
fn devnet(root: &Path) -> (PathBuf, PathBuf) {
    let home = root.join("pc");
    std::fs::create_dir_all(&home).unwrap();
    let dir = root.join("devnet");
    let hosts: Vec<String> = [
        "127.0.0.1:41000",
        "127.0.0.1:41002",
        "127.0.0.1:41004",
        "192.0.2.7:41000",
    ]
    .map(String::from)
    .to_vec();
    crate::devnet::init(&dir, 4, &hosts).unwrap();
    crate::devnet_trust::record(&home, &dir).unwrap();
    (home, dir)
}

/// The node directory's files, as (relative path, bytes).
fn tree(node: &Path) -> Vec<(String, Vec<u8>)> {
    let mut out = Vec::new();
    for e in std::fs::read_dir(node).unwrap() {
        let e = e.unwrap();
        let name = e.file_name().into_string().unwrap();
        if e.metadata().unwrap().is_dir() {
            for f in std::fs::read_dir(e.path()).unwrap() {
                let f = f.unwrap();
                out.push((
                    format!("{name}/{}", f.file_name().into_string().unwrap()),
                    std::fs::read(f.path()).unwrap(),
                ));
            }
        } else {
            out.push((name, std::fs::read(e.path()).unwrap()));
        }
    }
    out.sort();
    out
}

/// D6: the export marks the node moved, writes an owner-only archive, and leaves only the
/// marker; that node never starts here again, and is not moved twice.
#[test]
fn validator_export_moves_once() {
    use std::os::unix::fs::PermissionsExt as _;
    let root = scratch("once");
    let (home, dir) = devnet(&root);
    let file = root.join("node-3");
    export(&home, 3, &file).unwrap();
    assert_eq!(
        std::fs::metadata(&file).unwrap().permissions().mode() & 0o777,
        0o600
    );
    let mut left: Vec<String> = std::fs::read_dir(dir.join("node-3"))
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    left.sort();
    // Only the marker, and Commonware's hold file (its lock is bound to the inode).
    assert_eq!(left, [".hold", MOVED]);
    let devnet = Devnet::load(&dir, true).unwrap();
    assert!(devnet.node(&dir, 3).err().unwrap().contains("moved"));
    assert!(
        export(&home, 3, &root.join("again"))
            .unwrap_err()
            .contains("moved already")
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// D6: a validator that has started, or that sits on loopback, is not moved; nothing changes.
#[test]
fn export_refuses_a_started_node() {
    let root = scratch("started");
    let (home, dir) = devnet(&root);
    std::fs::create_dir(dir.join("node-3").join("voter-abc")).unwrap();
    let before = tree(&dir.join("node-3"));
    assert!(
        export(&home, 3, &root.join("f"))
            .unwrap_err()
            .contains("has started")
    );
    assert_eq!(
        tree(&dir.join("node-3")),
        before,
        "no marker, nothing removed"
    );
    assert!(!root.join("f").exists());
    assert!(
        export(&home, 0, &root.join("g"))
            .unwrap_err()
            .contains("loopback")
    );
    let _ = std::fs::remove_dir_all(&root);
}

/// D6: the import recreates the node's directory exactly, which then loads as node 3; the
/// selector is untouched.
#[test]
fn imported_node_has_its_directory() {
    let root = scratch("import");
    let (home, dir) = devnet(&root);
    let before = tree(&dir.join("node-3"));
    let file = root.join("node-3");
    export(&home, 3, &file).unwrap();
    let mac = root.join("mac");
    std::fs::create_dir(&mac).unwrap();
    let there = root.join("there");
    let imported = crate::devnet_move::import(&mac, &file, &there).unwrap();
    assert!(matches!(
        imported,
        crate::devnet_move::Imported::Validator(3)
    ));
    assert_eq!(tree(&there.join("node-3")), before);
    let devnet = Devnet::load(&there, true).unwrap();
    assert!(devnet.node(&there, 3).is_ok());
    assert!(!crate::devnet_trust::selector(&mac).exists());
    let _ = std::fs::remove_dir_all(&root);
}

/// D6: an archive naming a path outside a new node's layout is refused before anything is made.
#[test]
fn import_refuses_unsafe_members() {
    let root = scratch("unsafe");
    let (home, _) = devnet(&root);
    let file = root.join("node-3");
    export(&home, 3, &file).unwrap();
    let good: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    for (n, path) in [
        "../escape",
        "signer/../../x",
        "voter-1/x",
        "store-a/b/c",
        "/abs",
    ]
    .iter()
    .enumerate()
    {
        let mut bad = good.clone();
        bad["files"][0]["path"] = (*path).into();
        let f = root.join(format!("bad-{n}"));
        std::fs::write(&f, bad.to_string()).unwrap();
        let there = root.join(format!("into-{n}"));
        assert!(
            crate::devnet_move::import(&root, &f, &there).is_err(),
            "{path}"
        );
        assert!(!there.exists(), "{path}: nothing created");
    }
    let mut twice = good.clone();
    let first = twice["files"][0].clone();
    twice["files"].as_array_mut().unwrap().push(first);
    let f = root.join("twice");
    std::fs::write(&f, twice.to_string()).unwrap();
    assert!(crate::devnet_move::import(&root, &f, &root.join("into-twice")).is_err());
    let _ = std::fs::remove_dir_all(&root);
}

/// D6a: a running node (Commonware's `.hold` locked), an export written inside the node's own
/// directory, and an existing output are each refused with nothing changed.
#[test]
fn export_refuses_without_changing_anything() {
    let root = scratch("refuse");
    let (home, dir) = devnet(&root);
    let node = dir.join("node-3");
    let before = tree(&node);
    let held = std::fs::OpenOptions::new()
        .write(true)
        .open(node.join(".hold"))
        .unwrap();
    held.try_lock().unwrap();
    assert!(
        export(&home, 3, &root.join("a"))
            .unwrap_err()
            .contains("running")
    );
    drop(held);
    assert!(
        export(&home, 3, &node.join("signer").join("x"))
            .unwrap_err()
            .contains("outside")
    );
    std::fs::write(root.join("exists"), b"").unwrap();
    assert!(export(&home, 3, &root.join("exists")).is_err());
    assert_eq!(tree(&node), before, "no marker, nothing removed");
    let _ = std::fs::remove_dir_all(&root);
}

/// D6a: an archive without a signer record, or naming one entry as a file and a directory, is
/// refused before anything is made.
#[test]
fn import_refuses_an_impossible_layout() {
    let root = scratch("layout");
    let (home, _) = devnet(&root);
    let file = root.join("node-3");
    export(&home, 3, &file).unwrap();
    let good: Value = serde_json::from_slice(&std::fs::read(&file).unwrap()).unwrap();
    let mut no_signer = good.clone();
    no_signer["files"]
        .as_array_mut()
        .unwrap()
        .retain(|f| !f["path"].as_str().unwrap().starts_with("signer/"));
    let mut both = good.clone();
    both["files"]
        .as_array_mut()
        .unwrap()
        .push(json!({ "path": "signer", "data": "" }));
    for (n, bad) in [no_signer, both].iter().enumerate() {
        let f = root.join(format!("bad-{n}"));
        std::fs::write(&f, bad.to_string()).unwrap();
        let there = root.join(format!("into-{n}"));
        assert!(
            crate::devnet_move::import(&root, &f, &there).is_err(),
            "{n}"
        );
        assert!(!there.exists(), "{n}: nothing created");
    }
    let _ = std::fs::remove_dir_all(&root);
}
