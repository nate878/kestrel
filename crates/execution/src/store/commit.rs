//! G1 (certification) and G2–G3 (finalized application and publication).

use super::{
    Block, Error, Header, MAX_CHANGES, MAX_ENTRY_BYTES, MAX_PENDING_BLOCKS, MAX_PENDING_BYTES,
    MAX_RECEIPTS, Pending, Point, Reject, Retained, Roots, Store, Tip, decode_header,
    disk::Boundary,
};
use crate::{
    history, receipts,
    state::{self, scheme1},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use std::collections::BTreeSet;

/// Checks a header's three roots against the block's executed results (G1 step 2, M2).
pub(super) fn check_roots(
    header: &Header,
    state_root: &Digest,
    receipts: &[receipts::Receipt],
    history_before: (u64, Digest),
) -> Result<(), Reject> {
    if scheme1(state_root) != header.state_root {
        return Err(Reject::StateRoot);
    }
    if receipts::root(receipts) != header.receipts_root {
        return Err(Reject::ReceiptsRoot);
    }
    if history_before != (header.height, header.history_root) {
        return Err(Reject::HistoryRoot);
    }
    Ok(())
}

/// Refuses a block over the per-block bounds (storage spec, Limits).
fn check_counts(changes: usize, receipts: usize) -> Result<(), Reject> {
    if changes > MAX_CHANGES {
        return Err(Reject::TooManyChanges(changes));
    }
    if receipts > MAX_RECEIPTS {
        return Err(Reject::TooManyReceipts(receipts));
    }
    Ok(())
}

/// Refuses a block the WAL codec could not read back, or larger than `MAX_ENTRY_BYTES`
/// (storage spec, Limits).
pub(super) fn check_size(block: &Block) -> Result<(), Reject> {
    check_counts(block.changes.len(), block.receipts.len())?;
    let bytes = block.entry_bytes();
    if bytes > MAX_ENTRY_BYTES {
        return Err(Reject::TooLarge(bytes));
    }
    Ok(())
}

/// A value-length refusal is the block's fault; any other state error is a storage fault.
pub(super) fn reject_changes(e: state::Error) -> Result<Reject, Error> {
    match e {
        e @ state::Error::ValueLength { .. } => Ok(Reject::Changes(e)),
        e => Err(e.into()),
    }
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Answers a block's certification (G1). `Ok` only once the block is executed, every header
    /// root is checked and the block is synced to the WAL. The outer error is a storage fault.
    /// A speculative block is refused while the WAL holds `MAX_PENDING_BLOCKS` blocks or
    /// `MAX_PENDING_BYTES` above the committed height.
    pub async fn certify(self, block: Block) -> Result<(Self, Result<Digest, Reject>), Error> {
        self.write(block, true).await
    }

    /// G1 steps 1–3; `capped` applies the speculative bounds.
    async fn write(
        mut self,
        block: Block,
        capped: bool,
    ) -> Result<(Self, Result<Digest, Reject>), Error> {
        let pending = match self.execute(&block).await? {
            Ok(pending) => pending,
            Err(reject) => return Ok((self, Err(reject))),
        };
        let (height, digest) = (pending.header.height, pending.header.digest);
        if self.pending.contains_key(&(height, digest)) {
            return Ok((self, Ok(digest)));
        }
        let (blocks, bytes) = self.wal.above(self.applied.height);
        if capped
            && (blocks >= MAX_PENDING_BLOCKS
                || bytes.saturating_add(block.entry_bytes()) > MAX_PENDING_BYTES)
        {
            return Ok((self, Err(Reject::TooManyPending)));
        }
        self.stop_at(Point::BeforeWal)?;
        self.wal = self.wal.append(height, block).await?;
        self.stop_at(Point::AfterWal)?;
        self.pending.insert((height, digest), pending);
        Ok((self, Ok(digest)))
    }

    /// Executes `block` on its parent and checks its header (G1 steps 1–2): stages its state
    /// batch on the parent's, rebuilds its receipt tree, and stages its history leaf on the
    /// parent's staged MMR. Writes nothing.
    pub(super) async fn execute(&self, block: &Block) -> Result<Result<Pending<S>, Reject>, Error> {
        let header = match decode_header(&block.header).and_then(|h| {
            check_size(block)?;
            Ok(h)
        }) {
            Ok(h) => h,
            Err(r) => return Ok(Err(r)),
        };
        let parent = if header.parent == self.applied.digest {
            None
        } else {
            let key = (header.height.wrapping_sub(1), header.parent);
            match self.pending.get(&key) {
                Some(p) => Some(p),
                None => return Ok(Err(Reject::UnknownParent)),
            }
        };
        let parent_height = parent.map_or(self.applied.height, |p| p.header.height);
        if parent_height.checked_add(1) != Some(header.height) {
            return Ok(Err(Reject::Height));
        }
        let state = match self
            .state
            .stage(parent.map(|p| &p.state), &block.changes)
            .await
        {
            Ok(batch) => batch,
            Err(e) => return reject_changes(e).map(Err),
        };
        let history_before = match parent {
            Some(p) => p.history_next,
            None => (self.history.leaves(), self.history.root()?),
        };
        if let Err(r) = check_roots(&header, &state.root(), &block.receipts, history_before) {
            return Ok(Err(r));
        }
        let history = self
            .history
            .stage(parent.map(|p| &p.history), &header.digest);
        let history_next = history::batch_root(&history)?;
        Ok(Ok(Pending {
            header,
            state,
            history,
            history_next,
            retained: Retained {
                header: block.header.clone(),
                receipts: block.receipts.clone(),
            },
        }))
    }

    /// The roots a block on `parent` with these changes and receipts must carry (Q3). Writes
    /// nothing.
    pub async fn propose(
        &self,
        parent: &Digest,
        changes: &state::Changes,
        receipts: &[receipts::Receipt],
    ) -> Result<Result<Roots, Reject>, Error> {
        if let Err(r) = check_counts(changes.len(), receipts.len()) {
            return Ok(Err(r));
        }
        let parent = if *parent == self.applied.digest {
            None
        } else {
            match self.pending.values().find(|p| p.header.digest == *parent) {
                Some(p) => Some(p),
                None => return Ok(Err(Reject::UnknownParent)),
            }
        };
        let (height, history_root) = match parent {
            Some(p) => p.history_next,
            None => (self.history.leaves(), self.history.root()?),
        };
        let state = match self.state.stage(parent.map(|p| &p.state), changes).await {
            Ok(batch) => batch,
            Err(e) => return reject_changes(e).map(Err),
        };
        Ok(Ok(Roots {
            height,
            state_root: scheme1(&state.root()),
            receipts_root: receipts::root(receipts),
            history_root,
        }))
    }

    /// Catch-up (G5): executes, certifies and commits a block consensus has finalized, delivered
    /// in height order. Idempotent: the committed block, or its parent, is acknowledged again;
    /// a different block at either height contradicts finality and is corruption. A block past
    /// the next height is refused (a gap). A finalized block is never refused for the
    /// speculative bounds. The outer error is a storage fault, after which the caller must not
    /// acknowledge the block.
    pub async fn deliver(self, block: Block) -> Result<(Self, Result<(), Reject>), Error> {
        let header = match decode_header(&block.header) {
            Ok(h) => h,
            Err(r) => return Ok((self, Err(r))),
        };
        let applied = self.applied;
        let committed = if header.height == applied.height {
            Some(applied.digest)
        } else if header.height.checked_add(1) == Some(applied.height) {
            Some(applied.parent)
        } else if header.height < applied.height {
            // Below what restart keeps; marshal redelivers only above its processed height.
            None
        } else if header.height == applied.height + 1 {
            return self.deliver_next(block, header).await;
        } else {
            return Ok((self, Err(Reject::Height)));
        };
        if committed.is_some_and(|d| d != header.digest) {
            return Err(Error::Corrupt(format!(
                "finalized block {} at height {} differs from the committed one",
                header.digest, header.height
            )));
        }
        Ok((self, Ok(())))
    }

    async fn deliver_next(
        self,
        block: Block,
        header: Header,
    ) -> Result<(Self, Result<(), Reject>), Error> {
        if header.parent != self.applied.digest {
            return Err(Error::Corrupt(format!(
                "finalized block {} at height {} does not extend the committed block",
                header.digest, header.height
            )));
        }
        let (mut store, verdict) = self.write(block, false).await?;
        if let Err(r) = verdict {
            return Ok((store, Err(r)));
        }
        store.finalized.insert(header.digest);
        let store = store.advance().await?;
        if store.applied.digest != header.digest {
            return Err(Error::Corrupt(format!(
                "finalized block {} at height {} was certified but not committed",
                header.digest, header.height
            )));
        }
        Ok((store, Ok(())))
    }

    /// Records that `digest` is finalized, then commits every finalized block whose parent is
    /// committed, in height order (G2, G3). A block never certified here, or made stale by a
    /// finalized sibling, is refused and changes nothing; so is one already committed.
    pub async fn finalize(mut self, digest: Digest) -> Result<(Self, Result<(), Reject>), Error> {
        if !self.pending.keys().any(|(_, d)| *d == digest) {
            return Ok((self, Err(Reject::NotCertified)));
        }
        self.finalized.insert(digest);
        Ok((self.advance().await?, Ok(())))
    }

    /// Commits finalized blocks while the next one's parent is committed (G2: a block finalized
    /// ahead of its parent waits).
    pub(super) async fn advance(mut self) -> Result<Self, Error> {
        loop {
            let Some(next) = self.applied.height.checked_add(1) else {
                return Ok(self);
            };
            let key = self
                .pending
                .range((next, Digest::from([0; 32]))..)
                .take_while(|((h, _), _)| *h == next)
                .find(|((_, d), p)| {
                    p.header.parent == self.applied.digest && self.finalized.contains(d)
                })
                .map(|(k, _)| *k);
            let Some(pending) = key.and_then(|k| self.pending.remove(&k)) else {
                return Ok(self);
            };
            self = self.commit(pending).await?;
        }
    }

    /// G2 steps 1–4 for one block. Each block's own batches are applied, never a descendant's.
    pub(super) async fn commit(mut self, block: Pending<S>) -> Result<Self, Error> {
        let header = block.header;
        let state_root = self.expected_root(block.state.root());
        let record = Boundary {
            height: header.height,
            digest: header.digest,
            state_root,
            history_leaves: block.history_next.0,
            history_root: block.history_next.1,
        };
        // 1. The commit point.
        self.stop_at(Point::BeforeBoundary)?;
        self.boundary = self.boundary.put(record).await?;
        self.stop_at(Point::AfterBoundary)?;
        // 2. The history leaf.
        self.history = self.history.apply(&block.history).await?;
        if (self.history.leaves(), self.history.root()?)
            != self.expected_history(block.history_next)
        {
            return Err(Error::Corrupt(format!(
                "history MMR after block {} differs from its staged root",
                header.height
            )));
        }
        self.stop_at(Point::AfterHistory)?;
        // 3. The state batch, committed durably (Q4).
        self.state = self.state.apply(block.state).await.map_err(|e| match e {
            state::Error::StaleBatch => {
                Error::Corrupt(format!("block {}'s state batch is stale", header.height))
            }
            e => e.into(),
        })?;
        if self.state.root() != state_root {
            return Err(Error::Corrupt(format!(
                "state root after block {} differs from its header",
                header.height
            )));
        }
        self.stop_at(Point::AfterState)?;
        // 4. The retained-block archive (R3), synced.
        self.archive = self
            .archive
            .put(header.height, header.digest, block.retained)
            .await?;
        self.stop_at(Point::AfterArchive)?;
        // 5. Publication (G3).
        self.applied = header;
        self.published.set(Tip { header });
        self.stop_at(Point::AfterPublish)?;
        // G4 needs only blocks h − 1 and up.
        self.wal = self.wal.prune(header.height.saturating_sub(1)).await?;
        self.drop_stale();
        Ok(self)
    }

    /// Keeps only pending blocks that descend from the applied tip (Q3).
    fn drop_stale(&mut self) {
        let applied = self.applied;
        let mut live = BTreeSet::from([applied.digest]);
        self.pending.retain(|(h, d), p| {
            let keep = *h > applied.height && live.contains(&p.header.parent);
            if keep {
                live.insert(*d);
            }
            keep
        });
        self.finalized.retain(|d| live.contains(d));
    }

    #[cfg(not(test))]
    fn expected_root(&self, root: Digest) -> Digest {
        root
    }

    #[cfg(not(test))]
    fn expected_history(&self, next: (u64, Digest)) -> (u64, Digest) {
        next
    }

    #[cfg(test)]
    fn expected_history(&self, next: (u64, Digest)) -> (u64, Digest) {
        if self.hooks.wrong_history_root {
            (next.0, Digest::from([0xee; 32]))
        } else {
            next
        }
    }

    #[cfg(test)]
    fn expected_root(&self, root: Digest) -> Digest {
        if self.hooks.wrong_root {
            Digest::from([0xee; 32])
        } else {
            root
        }
    }
}
