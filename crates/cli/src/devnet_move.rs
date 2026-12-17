//! Moving a wallet's devnet access to another machine (network D6; plan P-9), devnet builds
//! only: `kestrel devnet export --wallet <file>` writes one owner-only file holding the current
//! devnet's genesis, its `devnet.json` and one client key (2 by default: the exporting machine
//! keeps its own); `kestrel devnet import <file> <dir>` checks it all, unpacks it into a new
//! directory behind the `import-unfinished` marker, then makes it the current devnet with that
//! client. A validator's signer record is never exported (plan P-8, for the owner); nor are the
//! wallet's words (`kestrel wallet restore` on the other machine).

use std::fs::{File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::os::unix::fs::{DirBuilderExt as _, OpenOptionsExt as _};
use std::path::Path;

use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, PRIVATE_KEY_LEN};
use kestrel_node::config::{Devnet, FILE, IMPORTING, read_plain_file};
use serde_json::{Value, json};
use zeroize::Zeroizing;

use crate::devnet::{CLIENTS, GENESIS, client_key_path};

/// The archive's kind and version.
const KIND: &str = "kestrel-devnet-wallet";
const VERSION: u64 = 1;
/// The largest archive read: a genesis, `devnet.json` and a never-started validator's
/// directory (about 150 KB) are far smaller.
pub const ARCHIVE_MAX: u64 = 16 * 1024 * 1024;

pub(crate) fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

pub(crate) fn unhex(text: &str) -> Option<Vec<u8>> {
    if !text.len().is_multiple_of(2) {
        return None;
    }
    (0..text.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(text.get(i..i + 2)?, 16).ok())
        .collect()
}

/// Writes the current devnet's wallet access for client `client` (2 or more, never the
/// exporting machine's own) to `file`, which must not exist: created owner-only, synced.
pub fn export(home: &Path, file: &Path, client: usize) -> Result<(), String> {
    let selected = crate::devnet_trust::select(home)?;
    if !(2..CLIENTS).contains(&client) || client == selected.client_index {
        return Err(format!(
            "Give client 2 or 3, other than this machine's ({}).",
            selected.client_index
        ));
    }
    // Only what was checked leaves: a key that is client `client`'s as `devnet.json` lists it,
    // the genesis this command checked (X1b), and `devnet.json` as parsed.
    let path = client_key_path(&selected.dir, client);
    let key = Zeroizing::new(read_plain_file(&path).map_err(|e| format!("{e}."))?);
    let signing = crate::devnet::client_key_from(&key, &path)?;
    if selected.devnet.clients.get(client) != Some(&signing.public_key().into()) {
        return Err(format!("{} is not client {client}'s key.", path.display()));
    }
    crate::chain::pins(&selected.genesis)?;
    let devnet = selected.devnet.to_json();
    let archive = Zeroizing::new(
        json!({
            "kind": KIND,
            "version": VERSION,
            "client": client,
            "genesis": hex(&selected.genesis),
            "devnet": devnet,
            "key": hex(&key),
        })
        .to_string(),
    );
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
    )
}

/// What an archive holds, checked.
struct Access {
    client: usize,
    genesis: Vec<u8>,
    devnet: String,
    key: Zeroizing<Vec<u8>>,
}

/// Reads and checks an archive: at most [`ARCHIVE_MAX`] bytes; its kind and version; the
/// genesis decodes; `devnet.json` loads as a devnet build's; the key is a client key that
/// `devnet.json` lists as that client.
/// An archive's JSON: at most [`ARCHIVE_MAX`] bytes.
pub(crate) fn read_json(file: &Path) -> Result<Value, String> {
    let mut bytes = Zeroizing::new(Vec::new());
    File::open(file)
        .map_err(|e| format!("Cannot read {}: {e}.", file.display()))?
        .take(ARCHIVE_MAX + 1)
        .read_to_end(&mut bytes)
        .map_err(|e| format!("Cannot read {}: {e}.", file.display()))?;
    let bad = |why: &str| format!("{} is not a devnet export: {why}.", file.display());
    if bytes.len() as u64 > ARCHIVE_MAX {
        return Err(bad("too large"));
    }
    serde_json::from_slice(&bytes).map_err(|_| bad("not JSON"))
}

fn read(file: &Path, v: &Value) -> Result<Access, String> {
    let bad = |why: &str| format!("{} is not a devnet wallet export: {why}.", file.display());
    if v["kind"] != KIND || v["version"] != VERSION {
        return Err(bad("another kind or version"));
    }
    let client = v["client"]
        .as_u64()
        .and_then(|k| usize::try_from(k).ok())
        .filter(|k| (1..CLIENTS).contains(k))
        .ok_or_else(|| bad("no client"))?;
    let genesis = v["genesis"]
        .as_str()
        .and_then(unhex)
        .ok_or_else(|| bad("no genesis"))?;
    // The checks a wallet command makes of its trust root (X1b), before anything is created.
    crate::chain::pins(&genesis).map_err(|e| bad(&format!("the genesis: {e}")))?;
    let devnet = v["devnet"]
        .as_str()
        .ok_or_else(|| bad("no devnet.json"))?
        .to_string();
    let parsed = Devnet::parse(&devnet).map_err(|e| bad(&e))?;
    parsed.check(true).map_err(|e| bad(&e))?;
    let key = Zeroizing::new(
        v["key"]
            .as_str()
            .and_then(unhex)
            .ok_or_else(|| bad("no key"))?,
    );
    let seed: &[u8; PRIVATE_KEY_LEN] = key
        .as_slice()
        .try_into()
        .map_err(|_| bad("not a client key"))?;
    let signing = CompositeSigningKey::from_bytes(seed, CompositePurpose::ValidatorConsensus)
        .map_err(|_| bad("not a client key"))?;
    if parsed.clients.get(client) != Some(&signing.public_key().into()) {
        return Err(bad("its devnet.json does not list that client key"));
    }
    Ok(Access {
        client,
        genesis,
        devnet,
        key,
    })
}

/// D6: checks the archive, creates `dir` (which must not exist) owner-only with the
/// `import-unfinished` marker, writes and syncs the genesis, `devnet.json` and the client key,
/// syncs the directories, removes the marker, then makes it the current devnet with that
/// client. Returns the client.
/// What an import brought.
#[derive(Debug)]
pub enum Imported {
    /// A wallet's access, with this client (now the current devnet).
    Wallet(usize),
    /// A validator: this node.
    Validator(usize),
}

/// Imports either kind of export into `dir`, which must not exist.
pub fn import(home: &Path, file: &Path, dir: &Path) -> Result<Imported, String> {
    let v = read_json(file)?;
    if v["kind"] == crate::devnet_move_node::KIND {
        return crate::devnet_move_node::import(file, &v, dir).map(Imported::Validator);
    }
    import_wallet(home, file, &v, dir).map(Imported::Wallet)
}

fn import_wallet(home: &Path, file: &Path, v: &Value, dir: &Path) -> Result<usize, String> {
    let access = read(file, v)?;
    crate::devnet_trust::selector_line(dir)?;
    let parent = dir
        .parent()
        .filter(|p| !p.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(dir)
        .map_err(|e| format!("Cannot create {}: {e}.", dir.display()))?;
    write(&dir.join(IMPORTING), b"")?;
    sync_dir(dir)?;
    std::fs::DirBuilder::new()
        .mode(0o700)
        .create(dir.join("clients"))
        .map_err(|e| format!("Cannot create {}/clients: {e}.", dir.display()))?;
    write(&dir.join(GENESIS), &access.genesis)?;
    write(&dir.join(FILE), access.devnet.as_bytes())?;
    write(&client_key_path(dir, access.client), &access.key)?;
    sync_dir(&dir.join("clients"))?;
    sync_dir(dir)?;
    // `dir`'s own entry is durable before the selector can name it.
    sync_dir(parent)?;
    std::fs::remove_file(dir.join(IMPORTING))
        .map_err(|e| format!("Cannot finish {}: {e}.", dir.display()))?;
    sync_dir(dir)?;
    crate::devnet_trust::record_client(home, dir, access.client)?;
    Ok(access.client)
}

/// Creates `path` owner-only (it must not exist), writes `bytes` and syncs it.
pub(crate) fn write(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let mut f = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(path)
        .map_err(|e| format!("Cannot create {}: {e}.", path.display()))?;
    f.write_all(bytes)
        .and_then(|()| f.sync_all())
        .map_err(|e| format!("Cannot write {}: {e}.", path.display()))
}

pub(crate) fn sync_dir(dir: &Path) -> Result<(), String> {
    File::open(dir)
        .and_then(|d| d.sync_all())
        .map_err(|e| format!("Cannot sync {}: {e}.", dir.display()))
}

#[cfg(test)]
#[path = "devnet_move_tests.rs"]
mod tests;
