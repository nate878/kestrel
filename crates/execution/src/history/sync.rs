//! Y2: the history MMR of a new or wiped node, synced to a finalized header X (storage spec
//! Y2). A peer supplies the pinned nodes at the retention boundary b; the leaves b … X.height − 1
//! are the digests of the headers Y3 verified. The result must hold X.height leaves with root
//! X.`history_root`. A peer's bad pins are its fault, never corruption: the MMR is discarded and
//! the peer dropped.

use super::{Error, History, MerkleError, config, hasher, merkle_err, proof_error};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_storage::merkle::{Location, full};
use commonware_utils::range::NonEmptyRange;

/// Leaves appended per applied batch while syncing; node-local, it changes no root.
const APPEND_CHUNK: usize = 4_096;

/// X: the header the history is synced to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Target {
    pub height: u64,
    pub history_root: Digest,
}

/// Why a peer's pins were refused (Y2). The peer is dropped; it is never corruption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SyncReject {
    /// Not `nodes_to_pin(b)`'s count, pins for genesis, or a pin CW found missing.
    Pins,
    /// The synced MMR does not hold X.height leaves with root X.`history_root` (Y2.3).
    Root,
}

/// How a history sync ended without an MMR: the peer's fault, or the node's.
#[derive(Debug)]
pub enum SyncFailure {
    Peer(SyncReject),
    /// A local storage error, or a b the node should not have asked for.
    Local(Error),
}

impl<E: commonware_storage::Context, S: Strategy> History<E, S> {
    /// What a peer supplies for a sync from `b`: the pinned nodes at b, in
    /// `Family::nodes_to_pin(b)` order (Y2.2). Pins below the pruning boundary are unavailable.
    pub async fn pins(&self, b: u64) -> Result<Vec<Digest>, Error> {
        todo!("red: history sync")
    }

    /// Y2: syncs the history MMR under `prefix` to `target` from the peer's `pins` at `b`,
    /// appending `digests`, the block digests of heights b … X.height − 1 in order. Leaves an
    /// interrupted sync already holds are reused (CW `init_sync`), so their digests are
    /// skipped. On a failed check the MMR is discarded.
    pub async fn sync(
        context: E,
        prefix: &str,
        strategy: S,
        target: Target,
        b: u64,
        pins: Vec<Digest>,
        digests: impl IntoIterator<Item = Digest>,
    ) -> Result<Self, SyncFailure> {
        todo!("red: history sync")
    }

    /// Y2.3: X.height leaves with root X.`history_root`, or the MMR is discarded.
    async fn check(self, target: Target) -> Result<Self, SyncFailure> {
        todo!("red: history sync")
    }
}
