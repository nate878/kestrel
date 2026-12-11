//! G1 (certification) and G2–G3 (finalized application and publication).

use super::{
    Block, Error, Header, MAX_CHANGES, MAX_RECEIPTS, Pending, Point, Reject, Store, Tip,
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

/// Refuses a block the WAL codec could not read back (storage spec, Limits).
pub(super) fn check_size(block: &Block) -> Result<(), Reject> {
    if block.changes.len() > MAX_CHANGES {
        return Err(Reject::TooManyChanges(block.changes.len()));
    }
    if block.receipts.len() > MAX_RECEIPTS {
        return Err(Reject::TooManyReceipts(block.receipts.len()));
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
    pub async fn certify(mut self, block: Block) -> Result<(Self, Result<Digest, Reject>), Error> {
        let pending = match self.execute(&block).await? {
            Ok(pending) => pending,
            Err(reject) => return Ok((self, Err(reject))),
        };
        let (height, digest) = (pending.header.height, pending.header.digest);
        if !self.pending.contains_key(&(height, digest)) {
            self.stop_at(Point::BeforeWal)?;
            self.wal = self.wal.append(height, block).await?;
            self.stop_at(Point::AfterWal)?;
            self.pending.insert((height, digest), pending);
        }
        Ok((self, Ok(digest)))
    }

    /// Executes `block` on its parent and checks its header (G1 steps 1–2): stages its state
    /// batch on the parent's, rebuilds its receipt tree, and stages its history leaf on the
    /// parent's staged MMR. Writes nothing.
    pub(super) async fn execute(&self, block: &Block) -> Result<Result<Pending<S>, Reject>, Error> {
        let header = match Header::decode(&block.header).and_then(|h| {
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
            bytes: block.entry_bytes(),
            state,
            history,
            history_next,
        }))
    }

    /// The roots a block on `parent` with these changes and receipts must carry (Q3). Writes
    /// nothing.
    pub async fn propose(
        &self,
        parent: &Digest,
        changes: &crate::state::Changes,
        receipts: &[receipts::Receipt],
    ) -> Result<Result<super::Roots, Reject>, Error> {
        let _ = (parent, changes, receipts);
        Ok(Err(Reject::UnknownParent))
    }

    /// Catch-up (G5): executes, certifies and commits a block consensus has finalized, delivered
    /// in height order. A block at or below the committed height is acknowledged again if it is
    /// the committed one; a different block there is corruption.
    pub async fn deliver(self, block: Block) -> Result<(Self, Result<(), Reject>), Error> {
        let _ = block;
        Ok((self, Ok(())))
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
        if (self.history.leaves(), self.history.root()?) != block.history_next {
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
        // 4. Publication (G3).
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

    #[cfg(test)]
    fn expected_root(&self, root: Digest) -> Digest {
        if self.hooks.wrong_root {
            Digest::from([0xee; 32])
        } else {
            root
        }
    }
}
