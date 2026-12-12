//! Y2: the history MMR of a new or wiped node, synced to a finalized header X (storage spec
//! Y2). A peer supplies the pinned nodes at the retention boundary b; the leaves b … X.height − 1
//! are the digests of the headers Y3 verified. The result must hold X.height leaves with root
//! X.`history_root`. A peer's bad pins are its fault, never corruption: the MMR is discarded and
//! the peer dropped.

use super::{Error, Family, History, MerkleError, config, hasher, merkle_err, proof_error};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_storage::merkle::{Family as _, Location, full};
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
    /// Not `nodes_to_pin(b)`'s count (none for b = 0 and genesis).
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
    /// appending `digests`, the block digests of heights b … X.height − 1 in order. Nothing an
    /// earlier attempt left is reused, so the MMR is built from the pins alone and its root
    /// covers every pin. On a failed check the MMR is discarded.
    pub async fn sync(
        context: E,
        prefix: &str,
        strategy: S,
        target: Target,
        b: u64,
        pins: Vec<Digest>,
        digests: impl IntoIterator<Item = Digest>,
    ) -> Result<Self, SyncFailure> {
        // Y2.1: genesis carries the root of no leaves; b = 0 needs no pins.
        if pins.len() != Family::nodes_to_pin(Location::new(b)).count() {
            return Err(SyncFailure::Peer(SyncReject::Pins));
        }
        if target.height == 0 {
            let mut history = Self::init(context.child("genesis"), prefix, strategy.clone())
                .await
                .map_err(SyncFailure::Local)?;
            if history.leaves() > 0 {
                history
                    .mmr
                    .destroy()
                    .await
                    .map_err(local("discard an earlier history"))?;
                history = Self::init(context.child("genesis"), prefix, strategy)
                    .await
                    .map_err(SyncFailure::Local)?;
            }
            return history.check(target).await;
        }
        let range =
            NonEmptyRange::new(Location::new(b)..Location::new(target.height)).map_err(|_| {
                SyncFailure::Local(Error::SyncRange {
                    b,
                    height: target.height,
                })
            })?;
        let sync = |pins| full::SyncConfig {
            config: config(prefix, strategy.clone()),
            range: range.clone(),
            pinned_nodes: Some(pins),
        };
        // With the count right and nothing reused, every CW error is the node's.
        let mut mmr = full::Merkle::init_sync(context.child("history"), sync(pins.clone()))
            .await
            .map_err(local("sync the history MMR"))?;
        if *mmr.leaves() > b {
            // Held peaks would stand in for the pins (Y2.3): start from the pins alone.
            mmr.destroy()
                .await
                .map_err(local("discard an earlier history"))?;
            mmr = full::Merkle::init_sync(context.child("history"), sync(pins))
                .await
                .map_err(local("sync the history MMR"))?;
        }
        let mut history = Self { mmr };
        let mut digests = digests.into_iter().peekable();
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
            .map_err(local("discard a mismatched history sync"))?;
        Err(SyncFailure::Peer(SyncReject::Root))
    }
}

fn local(op: &'static str) -> impl FnOnce(MerkleError) -> SyncFailure {
    move |source| SyncFailure::Local(merkle_err(op)(source))
}
