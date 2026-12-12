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
    /// Not `nodes_to_pin(b)`'s count (none for b = 0, as at genesis).
    Pins,
    /// The synced MMR does not hold X.height leaves with root X.`history_root` (Y2.3).
    Root,
}

/// How a history sync ended without an MMR: the peer's fault, or the node's.
#[derive(Debug)]
pub enum SyncFailure {
    Peer(SyncReject),
    /// A local storage error, or inputs the node should not have given: a b or height out of
    /// range, or not exactly the digests of b … X.height − 1.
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
        let mut sync = Self::sync_from(context, prefix, strategy, target, b, pins).await?;
        // Fused: a suffix that ended stays ended.
        let mut digests = digests.into_iter().fuse();
        while sync.room() > 0 {
            let chunk: Vec<Digest> = digests.by_ref().take(sync.room()).collect();
            if chunk.is_empty() {
                break;
            }
            sync = sync.append(&chunk).await.map_err(SyncFailure::Local)?;
        }
        if digests.next().is_some() {
            return Err(SyncFailure::Local(sync.too_many()));
        }
        sync.finish().await
    }

    /// Y2's start: the MMR under `prefix` built from the peer's `pins` at `b` alone, ready for
    /// the digests of b … X.height − 1 in bounded chunks ([`HistorySync`]).
    pub(crate) async fn sync_from(
        context: E,
        prefix: &str,
        strategy: S,
        target: Target,
        b: u64,
        pins: Vec<Digest>,
    ) -> Result<HistorySync<E, S>, SyncFailure> {
        // The node's own inputs, checked before CW sees them: a height within CW's range, and
        // b < X.height, or b = 0 at genesis, where the range is 0..1 (Y2.1).
        let range = NonEmptyRange::new(Location::new(b)..Location::new(target.height.max(1)))
            .ok()
            .filter(|_| Location::<Family>::new(target.height).is_valid())
            .ok_or(SyncFailure::Local(Error::SyncRange {
                b,
                height: target.height,
            }))?;
        if pins.len() != Family::nodes_to_pin(Location::new(b)).count() {
            return Err(SyncFailure::Peer(SyncReject::Pins));
        }
        // At genesis the range only lets CW's reset clear an earlier attempt; no leaf is
        // appended, so the MMR stays empty.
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
        Ok(HistorySync {
            history: Self { mmr },
            target,
            expected: target.height - b,
            got: 0,
        })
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

/// A history sync in progress (Y2): the MMR built from the pins at b, taking exactly the
/// digests of b … X.height − 1, in chunks of at most [`HistorySync::room`].
pub(crate) struct HistorySync<E: commonware_storage::Context, S: Strategy> {
    history: History<E, S>,
    target: Target,
    expected: u64,
    got: u64,
}

impl<E: commonware_storage::Context, S: Strategy> HistorySync<E, S> {
    /// How many digests to read before the next append: the rest, up to `APPEND_CHUNK`, so the
    /// caller's buffer is bounded too.
    pub(crate) fn room(&self) -> usize {
        usize::try_from(self.expected - self.got).map_or(APPEND_CHUNK, |r| r.min(APPEND_CHUNK))
    }

    fn too_many(&self) -> Error {
        Error::SyncDigests {
            expected: self.expected,
            got: self.expected + 1,
        }
    }

    /// Appends the next digests in order and syncs them, in MMR batches of at most
    /// `APPEND_CHUNK` whatever the slice's length. More than the suffix holds is the node's
    /// mistake.
    pub(crate) async fn append(mut self, digests: &[Digest]) -> Result<Self, Error> {
        let added = u64::try_from(digests.len()).unwrap_or(u64::MAX);
        if added > self.expected - self.got {
            return Err(self.too_many());
        }
        let h = hasher();
        for chunk in digests.chunks(APPEND_CHUNK) {
            let mut batch = self.history.mmr.new_batch();
            for digest in chunk {
                batch = batch.add(&h, digest);
            }
            let batch = batch.merkleize(self.history.mmr.mem(), &h);
            self.history = self.history.apply(&batch).await?;
        }
        self.got += added;
        Ok(self)
    }

    /// Y2.3: exactly the digests of b … X.height − 1, then X.height leaves with root
    /// X.`history_root`, or the MMR is discarded.
    pub(crate) async fn finish(self) -> Result<History<E, S>, SyncFailure> {
        if self.got < self.expected {
            return Err(SyncFailure::Local(Error::SyncDigests {
                expected: self.expected,
                got: self.got,
            }));
        }
        self.history.check(self.target).await
    }
}

fn local(op: &'static str) -> impl FnOnce(MerkleError) -> SyncFailure {
    move |source| SyncFailure::Local(merkle_err(op)(source))
}
