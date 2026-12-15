//! G1 (certification), G2–G3 (finalized application and publication) and G5 (delivery).

use super::{
    Block, Error, Header, MAX_CHANGES, MAX_ENTRY_BYTES, MAX_EXECUTED, MAX_PENDING_ACKS,
    MAX_RECEIPTS, Pending, Point, Reject, Retained, Roots, Store, Tip, disk::Boundary,
    input::Input,
};
use crate::{
    history, receipts,
    state::{self, scheme1},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use std::collections::{BTreeMap, BTreeSet};

/// Blocks to execute in order, each with its decoded header.
type Ancestors<'a> = Vec<(Header, Input<'a>)>;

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
    state::check_values(&block.changes).map_err(Reject::Changes)?;
    let bytes = block.entry_bytes();
    if bytes > MAX_ENTRY_BYTES {
        return Err(Reject::TooLarge(bytes));
    }
    Ok(())
}

/// A finalized block's refusal: corruption (execution BV3, storage G5).
pub(super) fn refused(r: Reject) -> Error {
    Error::Corrupt(format!("a finalized block is refused: {r:?}"))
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
    /// Answers a block's certification (G1): `Ok` once the block, bound to its header, is
    /// executed on its parent's state and every header root is checked. Binding comes first, so a
    /// held or committed state found by digest is this block's. It writes nothing durable: the
    /// executed state is cached in memory. When the parent's state is not held (evicted, or lost
    /// in a restart), `ancestry` supplies the blocks above the committed one up to the parent,
    /// oldest first, each admitted by `admit`, and they are executed again first (execution
    /// AP5). A block at or below the committed height certifies only if it is the committed one
    /// there. The outer error is a storage fault.
    pub(super) async fn certify_input<'a, B>(
        mut self,
        (header, input): (Header, Input<'a>),
        ancestry: impl DoubleEndedIterator<Item = B>,
        admit: impl Fn(B) -> Result<(Header, Input<'a>), Reject>,
    ) -> Result<(Self, Result<Digest, Reject>), Error> {
        if let Err(r) = input.bind() {
            return Ok((self, Err(r)));
        }
        if header.height <= self.applied.height {
            let verdict = match self.committed(header.height, &header.digest).await? {
                true => Ok(header.digest),
                false => Err(Reject::ForeignBranch),
            };
            return Ok((self, verdict));
        }
        if self.pending.contains_key(&(header.height, header.digest)) {
            return Ok((self, Ok(header.digest)));
        }
        let (base, chain) = match self.ancestors(&header, ancestry, admit) {
            Ok(found) => found,
            Err(r) => return Ok((self, Err(r))),
        };
        let replays = chain.len();
        // The missing ancestors, oldest first, each on the one before, then the block. Every
        // layer is held until the block's roots are checked.
        let mut executed: Vec<Pending<S>> = Vec::with_capacity(replays + 1);
        let mut refused = None;
        for (header, input) in chain.into_iter().chain([(header, input)]) {
            let parent = executed
                .last()
                .or(base.and_then(|key| self.pending.get(&key)));
            match self.run(input, &header, parent, &executed).await? {
                Ok(p) => executed.push(p),
                Err(r) => {
                    refused = Some(r);
                    break;
                }
            }
        }
        // The ancestors executed again, a refused one included.
        let replayed = executed.len() + usize::from(refused.is_some());
        self.rebuilds.record(replayed.min(replays), header.height);
        if let Some(r) = refused {
            return Ok((self, Err(r)));
        }
        for p in executed {
            self.pending.insert((p.header.height, p.header.digest), p);
        }
        self.evict((header.height, header.digest));
        Ok((self, Ok(header.digest)))
    }

    /// Where `header`'s parent chain meets a held state: the cached block it hangs from (`None`
    /// for the committed block), and the blocks above it, oldest first, taken from `ancestry`
    /// by parent digest. Only their headers are read: each is bound as it executes, and nothing
    /// is looked up by its digest before. A chain that passes the committed height without
    /// meeting the committed block is a foreign branch (G1). The whole walk runs before any
    /// ancestor executes, so a missing or foreign ancestor is refused before a tampered body
    /// above it is found.
    fn ancestors<'a, B>(
        &self,
        header: &Header,
        ancestry: impl DoubleEndedIterator<Item = B>,
        admit: impl Fn(B) -> Result<(Header, Input<'a>), Reject>,
    ) -> Result<(Option<(u64, Digest)>, Ancestors<'a>), Reject> {
        let applied = self.applied;
        let from = applied.height.saturating_add(1);
        let mut chain = Vec::new();
        let mut ancestry = ancestry.rev();
        let (mut height, mut digest) = (header.height.saturating_sub(1), header.parent);
        let base = loop {
            if digest == applied.digest {
                if height != applied.height {
                    return Err(Reject::Height);
                }
                break None;
            }
            if let Some(p) = self.pending.values().find(|p| p.header.digest == digest) {
                if p.header.height != height {
                    return Err(Reject::Height);
                }
                break Some((height, digest));
            }
            if height <= applied.height {
                return Err(Reject::ForeignBranch);
            }
            let next = ancestry.next().ok_or(Reject::MissingAncestry { from })?;
            let (found, input) = admit(next)?;
            if found.digest != digest {
                return Err(Reject::MissingAncestry { from });
            }
            if found.height != height {
                return Err(Reject::Height);
            }
            (height, digest) = (height.saturating_sub(1), found.parent);
            chain.push((found, input));
        };
        chain.reverse();
        Ok((base, chain))
    }

    /// Keeps the path from the committed block to `newest`, the block this certification just
    /// executed, whole, so the next block on it executes alone (G1; decision 0037). A cache hit,
    /// a committed block's recheck and a refusal do not call it: a hit's path is already held.
    /// Off that path it evicts leaves, lowest height first, until at most [`MAX_EXECUTED`]
    /// states are held in all, the path included, or only the path is.
    /// A leaf is a block no cached block builds on, so every cached block's parent stays cached
    /// or committed, as CW requires to stage on it. Removing a leaf can make its parent one.
    fn evict(&mut self, newest: (u64, Digest)) {
        if self.pending.len() <= MAX_EXECUTED {
            return;
        }
        // Every cached block's parent is cached or committed, so a path as long as the cache
        // is all of it: nothing to evict, and no working sets to build.
        if self.path(newest).count() == self.pending.len() {
            return;
        }
        let path: BTreeSet<(u64, Digest)> = self.path(newest).collect();
        let mut children: BTreeMap<Digest, usize> = BTreeMap::new();
        for p in self.pending.values() {
            *children.entry(p.header.parent).or_default() += 1;
        }
        let mut leaves: BTreeSet<(u64, Digest)> = self
            .pending
            .keys()
            .filter(|key| !children.contains_key(&key.1) && !path.contains(*key))
            .copied()
            .collect();
        while self.pending.len() > MAX_EXECUTED {
            let Some(leaf) = leaves.pop_first() else {
                return;
            };
            let Some(evicted) = self.pending.remove(&leaf) else {
                continue;
            };
            let parent = (leaf.0.saturating_sub(1), evicted.header.parent);
            if let Some(n) = children.get_mut(&parent.1) {
                *n -= 1;
                if *n == 0 && self.pending.contains_key(&parent) && !path.contains(&parent) {
                    leaves.insert(parent);
                }
            }
        }
    }

    /// The cached blocks from `newest` down through their cached parents.
    fn path(&self, newest: (u64, Digest)) -> impl Iterator<Item = (u64, Digest)> + '_ {
        std::iter::successors(Some(newest), |at| {
            let p = self.pending.get(at)?;
            Some((at.0.saturating_sub(1), p.header.parent))
        })
        .take_while(|at| self.pending.contains_key(at))
    }

    /// Whether the committed chain holds `digest` at `height`, at or below the committed
    /// height: the committed block, or the retained-block archive (R3).
    async fn committed(&self, height: u64, digest: &Digest) -> Result<bool, Error> {
        if height == self.applied.height {
            return Ok(*digest == self.applied.digest);
        }
        self.archive.has_at(height, digest).await
    }

    /// Stages an executed `block` on `parent`'s staged state, or the committed state for
    /// `None`, and checks its header (G1 steps 1–2): bounds its size, stages its state batch,
    /// rebuilds its receipt tree, and stages its history leaf on the parent's staged MMR. Writes
    /// nothing.
    pub(super) async fn stage(
        &self,
        block: Block,
        header: &Header,
        parent: Option<&Pending<S>>,
    ) -> Result<Result<Pending<S>, Reject>, Error> {
        let parent_height = parent.map_or(self.applied.height, |p| p.header.height);
        if parent_height.checked_add(1) != Some(header.height) {
            return Ok(Err(Reject::Height));
        }
        if let Err(r) = check_size(&block) {
            return Ok(Err(r));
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
        if let Err(r) = check_roots(header, &state.root(), &block.receipts, history_before) {
            return Ok(Err(r));
        }
        let history = self
            .history
            .stage(parent.map(|p| &p.history), &header.digest);
        let history_next = history::batch_root(&history)?;
        Ok(Ok(Pending {
            header: *header,
            block,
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
                None => {
                    let from = self.applied.height.saturating_add(1);
                    return Ok(Err(Reject::MissingAncestry { from }));
                }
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

    /// Catch-up (G5): commits a block consensus has finalized, delivered in height order. A
    /// block past the next height is refused (a gap), from its header alone. Its body is then
    /// bound to its header, so from there on its digest names it. A committed block in the
    /// acknowledgement window, `MAX_PENDING_ACKS` heights below the committed one, is answered
    /// again with nothing changed; a different block there, or any block below it, contradicts
    /// finality and is corruption. The next block must extend the committed one; its cached
    /// state is used, or it is executed again. A finalized block that fails binding, validity
    /// (execution BV3) or G1's checks is corruption. The outer error is a storage fault or
    /// corruption, after which the caller must not acknowledge the block.
    pub(super) async fn deliver_input(
        mut self,
        header: Header,
        input: Input<'_>,
    ) -> Result<(Self, Result<(), Reject>), Error> {
        let h = self.applied.height;
        if header.height > h && header.height - 1 != h {
            return Ok((self, Err(Reject::Height)));
        }
        input.bind().map_err(refused)?;
        if header.height <= h {
            if header.height < h.saturating_sub(MAX_PENDING_ACKS) {
                return Err(Error::Corrupt(format!(
                    "finalized block {} at height {} is below the acknowledgement window of committed height {h}",
                    header.digest, header.height
                )));
            }
            if !self.committed(header.height, &header.digest).await? {
                return Err(Error::Corrupt(format!(
                    "finalized block {} at height {} differs from the committed one",
                    header.digest, header.height
                )));
            }
            return Ok((self, Ok(())));
        }
        if header.parent != self.applied.digest {
            return Err(Error::Corrupt(format!(
                "finalized block {} at height {} does not extend the committed block",
                header.digest, header.height
            )));
        }
        let pending = match self.pending.remove(&(header.height, header.digest)) {
            Some(p) => p,
            None => match self.run(input, &header, None, &[]).await? {
                Ok(p) => p,
                Err(r) => {
                    return Err(Error::Corrupt(format!(
                        "finalized block {} at height {} fails certification: {r:?}",
                        header.digest, header.height
                    )));
                }
            },
        };
        Ok((self.commit(pending).await?, Ok(())))
    }

    /// G2 steps 1–5 for one finalized block whose parent is committed. Each block's own batches
    /// are applied, never a descendant's.
    pub(super) async fn commit(mut self, pending: Pending<S>) -> Result<Self, Error> {
        let Pending {
            header,
            block,
            state,
            history,
            history_next,
        } = pending;
        let retained = Retained {
            header: block.header.clone(),
            receipts: block.receipts.clone(),
        };
        let state_root = self.expected_root(state.root());
        let record = Boundary {
            height: header.height,
            digest: header.digest,
            state_root,
            history_leaves: history_next.0,
            history_root: history_next.1,
        };
        // 1. The WAL entry, then the commit point.
        self.stop_at(Point::BeforeWal)?;
        self.wal = self.wal.append(header.height, block).await?;
        self.stop_at(Point::AfterWal)?;
        self.boundary = self.boundary.put(record).await?;
        self.stop_at(Point::AfterBoundary)?;
        // 2. The history leaf.
        self.history = self.history.apply(&history).await?;
        if (self.history.leaves(), self.history.root()?) != self.expected_history(history_next) {
            return Err(Error::Corrupt(format!(
                "history MMR after block {} differs from its staged root",
                header.height
            )));
        }
        self.stop_at(Point::AfterHistory)?;
        // 3. The state batch, committed durably (Q4).
        self.state = self.state.apply(state).await.map_err(|e| match e {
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
        // 4. The retained-block archive (R3), synced, then the block's state size (Y6.2).
        self.archive = self
            .archive
            .put(header.height, header.digest, retained)
            .await?;
        self.recent.push(&header)?;
        self.stop_at(Point::AfterArchive)?;
        self.archive = self
            .archive
            .record_size(header.height, self.state.retained().end)
            .await?;
        self.stop_at(Point::AfterSize)?;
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
