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
        self.mmr
            .pinned_nodes_at(Location::new(b))
            .await
            .map_err(|source| proof_error(source, self.leaves(), b))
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
        if target.height == 0 {
            // Y2.1: genesis carries the root of no leaves, and needs no pins.
            if !pins.is_empty() {
                return Err(SyncFailure::Peer(SyncReject::Pins));
            }
            let history = Self::init(context, prefix, strategy)
                .await
                .map_err(SyncFailure::Local)?;
            return history.check(target).await;
        }
        let range =
            NonEmptyRange::new(Location::new(b)..Location::new(target.height)).map_err(|_| {
                SyncFailure::Local(Error::SyncRange {
                    b,
                    height: target.height,
                })
            })?;
        let cfg = full::SyncConfig {
            config: config(prefix, strategy),
            range,
            pinned_nodes: Some(pins),
        };
        let mmr = full::Merkle::init_sync(context.child("history"), cfg)
            .await
            .map_err(|source| match source {
                // CW checks the pins' count; any pin it then finds missing is the peer's too.
                MerkleError::InvalidPinnedNodes | MerkleError::MissingNode(_) => {
                    SyncFailure::Peer(SyncReject::Pins)
                }
                source => SyncFailure::Local(merkle_err("sync the history MMR")(source)),
            })?;
        let mut history = Self { mmr };
        let held = history.leaves().saturating_sub(b);
        let mut digests = digests
            .into_iter()
            .skip(usize::try_from(held).unwrap_or(usize::MAX))
            .peekable();
        let h = hasher();
        while digests.peek().is_some() {
            let mut batch = history.mmr.new_batch();
            for digest in digests.by_ref().take(APPEND_CHUNK) {
                batch = batch.add(&h, &digest);
            }
            let batch = batch.merkleize(history.mmr.mem(), &h);
            history = history.apply(&batch).await.map_err(SyncFailure::Local)?;
        }
        history.check(target).await
    }

    /// Y2.3: X.height leaves with root X.`history_root`, or the MMR is discarded.
    async fn check(self, target: Target) -> Result<Self, SyncFailure> {
        let root = self.root().map_err(SyncFailure::Local)?;
        if self.leaves() == target.height && root == target.history_root {
            return Ok(self);
        }
        self.mmr
            .destroy()
            .await
            .map_err(|e| SyncFailure::Local(merkle_err("discard a mismatched history sync")(e)))?;
        Err(SyncFailure::Peer(SyncReject::Root))
    }
}
