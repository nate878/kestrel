//! Moving a validator to another machine (network D6; owner, 2026-12-16, P-8 (a)): a dated
//! devnet exception to "a copied consensus key is retired, never reused", devnet builds and test
//! keys only, until bind after restart lands (M2's O1 design). `kestrel devnet export <i>
//! <file>` moves node i of the current devnet once, before it has ever started: it marks the
//! node `moved` (which `node start` refuses), writes one owner-only archive (the genesis,
//! `devnet.json` and the node's directory), then empties the node's directory but for the
//! marker. `kestrel devnet import <file> <dir>` unpacks it behind `import-unfinished`. Open
//! gap, accepted: one archive imported twice would vote twice.

use std::fs::OpenOptions;
use std::io::Write as _;
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::Path;

use kestrel_node::config::{Devnet, FILE, IMPORTING, MOVED, is_loopback};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::devnet::GENESIS;
use crate::devnet_move::{hex, sync_dir, unhex, write};

/// The archive's kind and version.
pub const KIND: &str = "kestrel-devnet-validator";
const VERSION: u64 = 1;
/// A never-started node's directory holds about 50 entries and 150 KB.
const FILES_MAX: usize = 256;
const BYTES_MAX: usize = 6 * 1024 * 1024;

/// A node directory's files: (path relative to it, bytes).
type Files = Vec<(String, Zeroizing<Vec<u8>>)>;

/// What a node's directory holds before its first start (network D2): its stores, its signer
/// record and the runtime's hold file. Anything else means it has started.
fn unstarted(name: &str) -> bool {
    name == "signer" || name == ".hold" || name.starts_with("store-")
}

/// A path component as init writes them.
fn plain(name: &str) -> bool {
    !name.is_empty()
        && name != "."
        && name != ".."
        && name.len() <= 128
        && name
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'_' | b'-'))
}

/// The node directory's files as (relative path, bytes): top-level entries that a never-started
/// node holds, each a regular file or a directory of regular files.
fn collect(node: &Path, index: usize) -> Result<Files, String> {
    let mut files = Vec::new();
    let mut total = 0usize;
    let mut take = |rel: String, path: &Path| -> Result<(), String> {
        let bytes = Zeroizing::new(
            kestrel_node::config::read_plain_file(path).map_err(|e| format!("{e}."))?,
        );
        total = total.saturating_add(bytes.len());
        if files.len() >= FILES_MAX || total > BYTES_MAX {
            return Err(format!(
                "Node {index}'s directory is larger than a new node's."
            ));
        }
        files.push((rel, bytes));
        Ok(())
    };
    let entries = |dir: &Path| -> Result<Vec<(String, std::fs::Metadata)>, String> {
        let mut out = Vec::new();
        for entry in
            std::fs::read_dir(dir).map_err(|e| format!("Cannot read {}: {e}.", dir.display()))?
        {
            let entry = entry.map_err(|e| format!("Cannot read {}: {e}.", dir.display()))?;
            let name = entry
                .file_name()
                .into_string()
                .map_err(|_| format!("{} holds a name that is not UTF-8.", dir.display()))?;
            let meta = entry
                .metadata()
                .map_err(|e| format!("Cannot read {}/{name}: {e}.", dir.display()))?;
            out.push((name, meta));
        }
        out.sort_by(|a, b| a.0.cmp(&b.0));
        Ok(out)
    };
    for (name, meta) in entries(node)? {
        if !unstarted(&name) || !plain(&name) {
            return Err(format!(
                "Node {index} has started (it holds {name}): a validator that has run is never moved."
            ));
        }
        if meta.is_file() {
            take(name.clone(), &node.join(&name))?;
        } else if meta.is_dir() {
            for (inner, kind) in entries(&node.join(&name))? {
                if !kind.is_file() || !plain(&inner) {
                    return Err(format!(
                        "{}/{name}/{inner} is not a plain file.",
                        node.display()
                    ));
                }
                take(format!("{name}/{inner}"), &node.join(&name).join(&inner))?;
            }
        } else {
            return Err(format!(
                "{}/{name} is not a plain file or directory.",
                node.display()
            ));
        }
    }
    Ok(files)
}

/// D6 (P-8 (a)): moves node `index` of the current devnet to `file`, which must not exist.
pub fn export(home: &Path, index: usize, file: &Path) -> Result<(), String> {
    let selected = crate::devnet_trust::select(home)?;
    let me = selected
        .devnet
        .nodes
        .get(index)
        .ok_or_else(|| format!("The devnet has no node {index}."))?;
    if is_loopback(me.host.as_deref()) {
        return Err(format!(
            "Node {index} is on loopback here. Give it the other machine's address with devnet init --host."
        ));
    }
    let node = selected.dir.join(format!("node-{index}"));
    if std::fs::symlink_metadata(node.join(MOVED)).is_ok() {
        return Err(format!("Node {index} was moved already."));
    }
    let files = collect(&node, index)?;
    crate::chain::pins(&selected.genesis)?;
    let archive = Zeroizing::new(
        json!({
            "kind": KIND,
            "version": VERSION,
            "index": index,
            "genesis": hex(&selected.genesis),
            "devnet": selected.devnet.to_json(),
            "files": files
                .iter()
                .map(|(path, bytes)| json!({ "path": path, "data": hex(bytes) }))
                .collect::<Vec<_>>(),
        })
        .to_string(),
    );
    // 1. The marker: from here node `index` never starts on this machine.
    write(&node.join(MOVED), b"")?;
    sync_dir(&node)?;
    // 2. The archive, owner-only and synced.
    let mut out = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(file)
        .map_err(|e| format!("Cannot create {}: {e}.", file.display()))?;
    out.write_all(archive.as_bytes())
        .and_then(|()| out.sync_all())
        .map_err(|e| format!("Cannot write {}: {e}.", file.display()))?;
    sync_dir(
        file.parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(Path::new(".")),
    )?;
    // 3. The source, all but the marker.
    for (path, _) in &files {
        let top = path.split('/').next().unwrap_or(path);
        let at = node.join(top);
        let removed = if at.is_dir() {
            std::fs::remove_dir_all(&at)
        } else {
            std::fs::remove_file(&at)
        };
        match removed {
            Ok(()) => {}
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("Cannot remove {}: {e}.", at.display())),
        }
    }
    sync_dir(&node)
}

/// D6: checks a validator archive whole, then creates `dir` (which must not exist) behind
/// `import-unfinished` with the genesis, `devnet.json` and the node's directory, all synced.
/// Returns the node's index. The selector is not touched.
pub fn import(file: &Path, v: &Value, dir: &Path) -> Result<usize, String> {
    let bad = |why: &str| format!("{} is not a validator export: {why}.", file.display());
    if v["version"] != VERSION {
        return Err(bad("another version"));
    }
    let genesis = v["genesis"]
        .as_str()
        .and_then(unhex)
        .ok_or_else(|| bad("no genesis"))?;
    crate::chain::pins(&genesis).map_err(|e| bad(&format!("the genesis: {e}")))?;
    let devnet = v["devnet"]
        .as_str()
        .ok_or_else(|| bad("no devnet.json"))?
        .to_string();
    let parsed = Devnet::parse(&devnet).map_err(|e| bad(&e))?;
    parsed.check(true).map_err(|e| bad(&e))?;
    let index = v["index"]
        .as_u64()
        .and_then(|i| usize::try_from(i).ok())
        .filter(|&i| i < parsed.nodes.len())
        .ok_or_else(|| bad("no node"))?;
    let listed = v["files"].as_array().ok_or_else(|| bad("no files"))?;
    if listed.len() > FILES_MAX {
        return Err(bad("too many files"));
    }
    let mut files: Files = Vec::with_capacity(listed.len());
    let mut total = 0usize;
    for f in listed {
        let path = f["path"]
            .as_str()
            .ok_or_else(|| bad("a file without a path"))?;
        let parts: Vec<&str> = path.split('/').collect();
        if parts.len() > 2 || !parts.iter().all(|p| plain(p)) || !unstarted(parts[0]) {
            return Err(bad(&format!("an unexpected path {path:.64}")));
        }
        if files
            .iter()
            .any(|(p, _): &(String, Zeroizing<Vec<u8>>)| p == path)
        {
            return Err(bad(&format!("{path} twice")));
        }
        let data = Zeroizing::new(
            f["data"]
                .as_str()
                .and_then(unhex)
                .ok_or_else(|| bad("bad data"))?,
        );
        total = total.saturating_add(data.len());
        if total > BYTES_MAX {
            return Err(bad("too large"));
        }
        files.push((path.to_string(), data));
    }
    crate::devnet_trust::selector_line(dir)?;
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let mkdir = |d: &Path| {
        std::fs::DirBuilder::new()
            .mode(0o700)
            .create(d)
            .map_err(|e| format!("Cannot create {}: {e}.", d.display()))
    };
    mkdir(dir)?;
    write(&dir.join(IMPORTING), b"")?;
    sync_dir(dir)?;
    write(&dir.join(GENESIS), &genesis)?;
    write(&dir.join(FILE), devnet.as_bytes())?;
    let node = dir.join(format!("node-{index}"));
    mkdir(&node)?;
    let mut made = Vec::new();
    for (path, data) in &files {
        if let Some((sub, _)) = path.split_once('/')
            && !made.iter().any(|m| m == sub)
        {
            mkdir(&node.join(sub))?;
            made.push(sub.to_string());
        }
        write(&node.join(path), data)?;
    }
    for sub in &made {
        sync_dir(&node.join(sub))?;
    }
    sync_dir(&node)?;
    sync_dir(dir)?;
    sync_dir(parent)?;
    std::fs::remove_file(dir.join(IMPORTING))
        .map_err(|e| format!("Cannot finish {}: {e}.", dir.display()))?;
    sync_dir(dir)?;
    Ok(index)
}

#[cfg(test)]
#[path = "devnet_move_node_tests.rs"]
mod tests;
