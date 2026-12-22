//! The machine's current devnet (wallet-trust X1a, X1b, X1e; decision 0054 D-4; network D6),
//! compiled only with the CLI's `devnet` feature: `~/.kestrel/devnet` holds the directory of the
//! devnet `kestrel devnet init` made or `kestrel devnet import` unpacked last, then, after an
//! import, a second line: the wallet's client key. A wallet command reads it once, at its
//! start; the devnet's genesis file, read once, is all it trusts.

use std::fs::File;
use std::io::Write as _;
use std::os::fd::AsRawFd as _;
use std::os::unix::fs::OpenOptionsExt as _;
use std::path::{Path, PathBuf};

use kestrel_crypto::composite::CompositeSigningKey;
use kestrel_node::config::{Devnet, read_plain_file};

/// The selector's name in `~/.kestrel`.
const SELECTOR: &str = "devnet";
/// A selector is one path: at most this long.
const SELECTOR_MAX: usize = 4_096;
/// The wallets' client key when the selector names none (decision 0052: client 1).
pub const WALLET_CLIENT: usize = 1;

/// What one command uses of the selected devnet. The genesis bytes are the ones read once at
/// the start; nothing re-reads the selector or the genesis later (X1a).
pub struct Selected {
    /// The devnet's directory, as the selector names it.
    pub dir: PathBuf,
    pub devnet: Devnet,
    pub genesis: Vec<u8>,
    pub client: CompositeSigningKey,
    /// Which client key: the selector's, or [`WALLET_CLIENT`].
    pub client_index: usize,
    /// The exclusive lock on that client's key, held for the command's whole run (X1e).
    pub lock: File,
}

/// `~/.kestrel/devnet` under `home`.
pub fn selector(home: &Path) -> PathBuf {
    home.join(".kestrel").join(SELECTOR)
}

/// Records `dir` as the machine's current devnet, with client 1.
pub fn record(home: &Path, dir: &Path) -> Result<(), String> {
    record_client(home, dir, WALLET_CLIENT)
}

/// Records `dir` and client `client` (named when it is not client 1): written beside the
/// selector, synced, renamed over it and its directory synced, so a reader sees the old
/// selector or the new one, and the new one survives a crash.
pub fn record_client(home: &Path, dir: &Path, client: usize) -> Result<(), String> {
    let dir =
        std::fs::canonicalize(dir).map_err(|e| format!("cannot resolve {}: {e}", dir.display()))?;
    let path = selector(home);
    let parent = path.parent().unwrap_or(home);
    crate::wallet::prepare_parent(parent).map_err(|e| e.to_string())?;
    let line = selector_line(&dir)?;
    let staged = parent.join(format!(".{SELECTOR}.{}", std::process::id()));
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&staged)
        .map_err(|e| format!("cannot write {}: {e}", staged.display()))?;
    let text = if client == WALLET_CLIENT {
        format!("{line}\n")
    } else {
        format!("{line}\n{client}\n")
    };
    file.write_all(text.as_bytes())
        .and_then(|()| file.sync_all())
        .map_err(|e| format!("cannot write {}: {e}", staged.display()))?;
    // `.kestrel` may be new: its entry in the home is made durable too.
    File::open(home)
        .and_then(|d| d.sync_all())
        .map_err(|e| format!("cannot sync {}: {e}", home.display()))?;
    std::fs::rename(&staged, &path).map_err(|e| {
        let _ = std::fs::remove_file(&staged);
        format!("cannot write {}: {e}", path.display())
    })?;
    File::open(parent)
        .and_then(|d| d.sync_all())
        .map_err(|e| format!("cannot sync {}: {e}", parent.display()))
}

/// Reads the selector under `home` once, then the devnet it names: a devnet holding
/// `init-unfinished` is refused (network D1), its genesis is read once, and client key 1 is
/// locked, or the command is refused while another holds it.
pub fn select(home: &Path) -> Result<Selected, String> {
    let path = selector(home);
    let bytes = read_plain_file(&path).map_err(|e| {
        if std::fs::symlink_metadata(&path).is_err_and(|e| e.kind() == std::io::ErrorKind::NotFound)
        {
            "No devnet on this machine yet. Create one with scripts/devnet.sh 4 <dir>, then try again."
                .to_string()
        } else {
            format!("{e}.")
        }
    })?;
    if bytes.len() > SELECTOR_MAX {
        return Err(format!("{} is not a devnet's path.", path.display()));
    }
    let text = String::from_utf8(bytes)
        .map_err(|_| format!("{} is not a devnet's path.", path.display()))?;
    let (dir, client) = parse_selector(&text)
        .ok_or_else(|| format!("{} is not a devnet's path.", path.display()))?;
    // Compiled only in a devnet build, which may run beyond loopback (network D1).
    let devnet = Devnet::load(&dir, true).map_err(|e| format!("The current devnet: {e}."))?;
    // The file init writes, whatever `devnet.json` names: the node list never chooses the
    // trust root (X1b).
    let genesis = read_plain_file(&dir.join(crate::devnet::GENESIS))
        .map_err(|e| format!("The current devnet: {e}."))?;
    // The key is read from the locked file itself, so identity and lock are one file (X1e).
    let (lock, key) = lock_client(&dir, client)?;
    // X1b: a client key `devnet.json` does not list is refused.
    if devnet.clients.get(client) != Some(&key.public_key().into()) {
        return Err(format!(
            "The current devnet does not list client {client}'s key."
        ));
    }
    Ok(Selected {
        dir,
        devnet,
        genesis,
        client: key,
        client_index: client,
        lock,
    })
}

/// The selector's lines: an absolute directory, then optionally a client 1 to
/// `CLIENTS - 1` (client 0 is the load client's).
fn parse_selector(text: &str) -> Option<(PathBuf, usize)> {
    let mut lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
    let dir = PathBuf::from(lines.next()?);
    let client = match lines.next() {
        None => WALLET_CLIENT,
        Some(k) if k.len() == 1 => k
            .parse()
            .ok()
            .filter(|k| (1..crate::devnet::CLIENTS).contains(k))?,
        Some(_) => return None,
    };
    (dir.is_absolute() && lines.next().is_none()).then_some((dir, client))
}

/// A directory as the selector's first line: UTF-8, no line break.
pub fn selector_line(dir: &Path) -> Result<&str, String> {
    dir.to_str()
        .filter(|l| !l.contains('\n'))
        .ok_or_else(|| format!("{} cannot be named in the selector", dir.display()))
}

/// X1e: an exclusive, non-blocking lock on the devnet's `clients/client-<k>.key`, and the key
/// read from that locked file.
pub fn lock_client(dir: &Path, client: usize) -> Result<(File, CompositeSigningKey), String> {
    let path = crate::devnet::client_key_path(dir, client);
    let file = std::fs::OpenOptions::new()
        .read(true)
        .custom_flags(libc::O_NOFOLLOW)
        .open(&path)
        .map_err(|e| format!("Cannot open {}: {e}.", path.display()))?;
    // SAFETY: `flock` on a descriptor this function owns, with constant flags.
    if unsafe { libc::flock(file.as_raw_fd(), libc::LOCK_EX | libc::LOCK_NB) } != 0 {
        let e = std::io::Error::last_os_error();
        return Err(if e.raw_os_error() == Some(libc::EWOULDBLOCK) {
            "Another wallet command is running on this devnet.".into()
        } else {
            format!("Cannot lock {}: {e}.", path.display())
        });
    }
    let mut bytes = zeroize::Zeroizing::new(Vec::new());
    std::io::Read::read_to_end(&mut std::io::Read::take(&file, 64), &mut bytes)
        .map_err(|e| format!("Cannot read {}: {e}.", path.display()))?;
    let key = crate::devnet::client_key_from(&bytes, &path)
        .map_err(|e| format!("The current devnet: {e}."))?;
    Ok((file, key))
}

#[cfg(test)]
#[path = "devnet_trust_tests.rs"]
mod tests;
