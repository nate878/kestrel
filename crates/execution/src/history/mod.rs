//! The history MMR behind every header's `history_root` (storage spec M1–M4, wallet-trust H1).
//!
//! Leaf i is the block digest of height i. The header at height h carries the root over leaves
//! 0 … h − 1, so genesis carries the root of no leaves. Every root and proof uses
//! `inactive_peaks = 0` and `Standard<Sha256>` with `Bagging::ForwardFold`.

use commonware_cryptography::{Sha256, sha256::Digest};
use commonware_parallel::Strategy;
use commonware_runtime::buffer::paged::CacheRef;
use commonware_storage::merkle::{
    self, Bagging, Location, batch::MerkleizedBatch, full, hasher::Standard, mmr,
};
use commonware_utils::{NZU16, NZU64, NZUsize};
use std::sync::Arc;

mod sync;
#[cfg(test)]
mod sync_tests;
#[cfg(test)]
mod tests;

pub use sync::{SyncFailure, SyncReject, Target};

pub type Family = mmr::Family;
/// A merkleized, unapplied run of leaves chained on the persisted MMR (M2).
pub type Batch<S> = Arc<MerkleizedBatch<Family, Digest, S>>;
pub type Proof = mmr::Proof<Digest>;
pub type MerkleError = merkle::Error<Family>;

/// Every history root and proof folds all peaks (wallet-trust H1).
pub const INACTIVE_PEAKS: usize = 0;

/// The history hasher: SHA-256 with forward-fold bagging (wallet-trust H1).
pub const fn hasher() -> Standard<Sha256> {
    Standard::new(Bagging::ForwardFold)
}

#[derive(Debug)]
pub enum Error {
    Merkle {
        op: &'static str,
        source: MerkleError,
    },
    /// The requested leaf is pruned or past the requested size, or the size is past the MMR's:
    /// the request is answered "not available" and is never corruption (storage spec P4).
    Unavailable { leaves: u64, height: u64 },
    /// A history sync to a header at `height` needs b < height within CW's range, or b = 0
    /// at genesis (Y2).
    SyncRange { b: u64, height: u64 },
    /// A history sync needs exactly the digests of b … X.height − 1 (Y2.2). `got` counts at
    /// most one past `expected`: the digest that showed the suffix too long.
    SyncDigests { expected: u64, got: u64 },
}

impl core::fmt::Display for Error {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Merkle { op, source } => write!(f, "{op}: {source}"),
            Self::Unavailable { leaves, height } => {
                write!(f, "no proof of leaf {height} at size {leaves} is available")
            }
            Self::SyncRange { b, height } => {
                write!(
                    f,
                    "a history sync from {b} to height {height} is out of range"
                )
            }
            Self::SyncDigests { expected, got } if got > expected => {
                write!(f, "a history sync needs {expected} digests, not more")
            }
            Self::SyncDigests { expected, got } => {
                write!(f, "a history sync needs {expected} digests, not {got}")
            }
        }
    }
}

impl std::error::Error for Error {}

fn merkle_err(op: &'static str) -> impl FnOnce(MerkleError) -> Error {
    move |source| Error::Merkle { op, source }
}

/// Node-local tuning; none of it changes a root. Nodes per journal blob places them on disk, so
/// it is in the storage configuration ID.
pub(crate) const PRODUCTION_ITEMS_PER_BLOB: u64 = 1 << 16;
#[cfg(not(test))]
const ITEMS_PER_BLOB: u64 = PRODUCTION_ITEMS_PER_BLOB;
/// Tests use 4,096, so pruning removes whole blobs without hundreds of thousands of nodes.
#[cfg(test)]
const ITEMS_PER_BLOB: u64 = 4_096;
pub(crate) const PAGE_SIZE: u16 = 4_096;
const PAGE_CACHE_PAGES: usize = 256;
const IO_BUFFER: usize = 1 << 16;

fn config<S: Strategy>(prefix: &str, strategy: S) -> full::Config<S> {
    full::Config {
        journal_partition: format!("{prefix}-history-nodes"),
        metadata_partition: format!("{prefix}-history-pins"),
        items_per_blob: NZU64!(ITEMS_PER_BLOB),
        write_buffer: NZUsize!(IO_BUFFER),
        replay_buffer: NZUsize!(IO_BUFFER),
        strategy,
        page_cache: CacheRef::new(NZU16!(PAGE_SIZE), NZUsize!(PAGE_CACHE_PAGES)),
    }
}

/// The persisted history MMR of one node.
pub struct History<E: commonware_storage::Context, S: Strategy> {
    mmr: full::Merkle<Family, E, Digest, S>,
}

impl<E: commonware_storage::Context, S: Strategy> History<E, S> {
    /// Opens the history MMR, creating it empty if absent. Commonware recovers a torn tail to
    /// the last complete leaf and keeps every complete leaf, so G4 sees a leaf past the boundary
    /// instead of losing it.
    pub async fn init(context: E, prefix: &str, strategy: S) -> Result<Self, Error> {
        let mmr = full::Merkle::init(
            context.child("history"),
            &hasher(),
            config(prefix, strategy),
        )
        .await
        .map_err(merkle_err("open the history MMR"))?;
        Ok(Self { mmr })
    }

    /// The number of applied leaves: the applied height plus one.
    pub fn leaves(&self) -> u64 {
        *self.mmr.leaves()
    }

    /// The applied root.
    pub fn root(&self) -> Result<Digest, Error> {
        self.mmr
            .root(&hasher(), INACTIVE_PEAKS)
            .map_err(merkle_err("compute the history root"))
    }

    /// Stages one block digest on `parent`, or on the applied MMR (M2). Nothing is written.
    pub fn stage(&self, parent: Option<&Batch<S>>, block: &Digest) -> Batch<S> {
        let h = hasher();
        match parent {
            None => self
                .mmr
                .new_batch()
                .add(&h, block)
                .merkleize(self.mmr.mem(), &h),
            Some(parent) => parent
                .new_batch()
                .add(&h, block)
                .merkleize(self.mmr.mem(), &h),
        }
    }

    /// Applies one staged batch and syncs it (G2 step 2).
    pub async fn apply(self, batch: &Batch<S>) -> Result<Self, Error> {
        let mmr = self
            .mmr
            .apply_batch(batch)
            .map_err(merkle_err("apply a history batch"))?;
        let mmr = mmr
            .sync()
            .await
            .map_err(merkle_err("sync the history MMR"))?;
        Ok(Self { mmr })
    }

    /// Appends `digests` as leaves, one synced batch per 4,096 (tests only: long chains).
    #[cfg(test)]
    pub(crate) async fn append_all(mut self, digests: &[Digest]) -> Result<Self, Error> {
        let h = hasher();
        for chunk in digests.chunks(4_096) {
            let mut batch = self.mmr.new_batch();
            for digest in chunk {
                batch = batch.add(&h, digest);
            }
            let batch = batch.merkleize(self.mmr.mem(), &h);
            self = self.apply(&batch).await?;
        }
        Ok(self)
    }

    /// Prunes the leaves below `below`, keeping the pinned nodes the root and every retained
    /// leaf's proof need (M3).
    pub async fn prune(self, below: u64) -> Result<Self, Error> {
        let mmr = self
            .mmr
            .prune(Location::new(below))
            .await
            .map_err(merkle_err("prune the history MMR"))?;
        Ok(Self { mmr })
    }

    /// The oldest retained leaf: every leaf from here to [`Self::leaves`] has a proof (M3).
    pub fn oldest(&self) -> u64 {
        *self.mmr.bounds().start
    }

    /// A proof of the leaf at `height` against the root over the first `leaves` leaves: the
    /// `history_root` of the anchor at height `leaves` (M4). The request is checked against the
    /// retained window before anything is built, and a leaf pruned meanwhile is still
    /// [`Error::Unavailable`], not corruption.
    pub async fn proof(&self, leaves: u64, height: u64) -> Result<Proof, Error> {
        if leaves > self.leaves() || height >= leaves || height < self.oldest() {
            return Err(Error::Unavailable { leaves, height });
        }
        self.mmr
            .historical_proof(
                &hasher(),
                Location::new(leaves),
                Location::new(height),
                INACTIVE_PEAKS,
            )
            .await
            .map_err(|source| proof_error(source, leaves, height))
    }
}

/// A pruned or out-of-range leaf found while building a proof is unavailable, not a storage
/// error (P4); every other CW error keeps its context.
pub(crate) fn proof_error(source: MerkleError, leaves: u64, height: u64) -> Error {
    match source {
        MerkleError::ElementPruned(_) | MerkleError::RangeOutOfBounds(_) => {
            Error::Unavailable { leaves, height }
        }
        source => Error::Merkle {
            op: "build a history proof",
            source,
        },
    }
}

/// The leaf count and root a staged batch represents.
pub fn batch_root<S: Strategy>(batch: &Batch<S>) -> Result<(u64, Digest), Error> {
    let root = batch
        .root(&hasher(), INACTIVE_PEAKS)
        .map_err(merkle_err("compute a staged history root"))?;
    Ok((*batch.leaves(), root))
}
