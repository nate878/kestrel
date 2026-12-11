//! Creating a node's storage from genesis, and G4's restart.

use super::{
    Block, Error, Header, Pending, Published, Reject, Store, Tip,
    commit::{check_roots, check_size, reject_changes},
    disk::{BoundaryStore, Wal},
};
use crate::{
    history::{self, History},
    state::{Layout, State, scheme1},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::sync::RwLock;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

fn corrupt(what: impl Into<String>) -> Error {
    Error::Corrupt(what.into())
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Creates every store in an empty data directory and commits the genesis block through
    /// G1–G3 like any other. The storage configuration ID is written last, so a stop part-way
    /// leaves nothing that opens (Q1).
    pub async fn create(context: E, layout: &Layout<T, S>, genesis: Block) -> Result<Self, Error> {
        let prefix = &layout.prefix;
        let state = State::fresh(context.child("state"), layout).await?;
        let history = History::init(
            context.child("history"),
            prefix,
            layout.strategy.clone(),
            None,
        )
        .await?;
        let boundary = BoundaryStore::init(context.child("boundary"), prefix).await?;
        let (wal, entries) = Wal::init(context.child("wal"), prefix, 0).await?;
        if history.leaves() != 0 || boundary.get().is_some() || !entries.is_empty() {
            return Err(Error::NotFresh);
        }

        let header = Header::decode(&genesis.header).map_err(Error::BadGenesis)?;
        check_size(&genesis).map_err(Error::BadGenesis)?;
        if header.height != 0 || header.parent != Digest::from([0; 32]) {
            return Err(Error::BadGenesis(Reject::Height));
        }
        let state_batch = match state.stage(None, &genesis.changes).await {
            Ok(batch) => batch,
            Err(e) => return Err(Error::BadGenesis(reject_changes(e)?)),
        };
        let empty = (history.leaves(), history.root()?);
        check_roots(&header, &state_batch.root(), &genesis.receipts, empty)
            .map_err(Error::BadGenesis)?;
        let history_batch = history.stage(None, &header.digest);
        let pending = Pending {
            header,
            bytes: genesis.entry_bytes(),
            state: state_batch,
            history_next: history::batch_root(&history_batch)?,
            history: history_batch,
        };

        let config = context.child("config_write");
        let mut store = Self::assemble(state, history, boundary, wal, header);
        store.wal = store.wal.append(0, genesis).await?;
        store = store.commit(pending).await?;
        State::record_id(config, layout).await?;
        Ok(store)
    }

    /// Reopens storage after any stop (G4): recovers both stores to the boundary record, replays
    /// the WAL's certified blocks above it, commits those consensus reports `finalized` (by
    /// height) in parent order, and only then publishes. Returns the finalized blocks the WAL
    /// does not hold: the caller delivers them (G5).
    pub async fn open(
        context: E,
        layout: &Layout<T, S>,
        finalized: &BTreeMap<u64, Digest>,
    ) -> Result<(Self, BTreeMap<u64, Digest>), Error> {
        let finalized: BTreeSet<Digest> = finalized.values().copied().collect();
        let finalized = &finalized;
        let prefix = &layout.prefix;
        // Checks the configuration ID before any database opens (Q1). QMDB rewinds to its last
        // committed batch.
        let mut state = State::open(context.child("state"), layout).await?;
        let boundary = BoundaryStore::init(context.child("boundary"), prefix).await?;
        let record = boundary
            .get()
            .ok_or_else(|| corrupt("no boundary record"))?;
        let h = record.height;
        let leaves = h
            .checked_add(1)
            .ok_or_else(|| corrupt("boundary height overflows"))?;
        let (wal, entries) = Wal::init(context.child("wal"), prefix, h.saturating_sub(1)).await?;
        let mut blocks = BTreeMap::new();
        for (height, block) in entries {
            let header = Header::decode(&block.header)
                .map_err(|r| corrupt(format!("WAL block at {height}: {r:?}")))?;
            if header.height != height {
                return Err(corrupt(format!(
                    "WAL block in section {height} has another height"
                )));
            }
            blocks.insert((height, header.digest), (header, block));
        }
        let (header, block) = blocks.get(&(h, record.digest)).ok_or_else(|| {
            corrupt(format!(
                "block {h} of the boundary record is not in the WAL"
            ))
        })?;

        // 1. The history MMR: at h + 1 leaves, or at h and re-append h's digest.
        let mut history = History::init(
            context.child("history"),
            prefix,
            layout.strategy.clone(),
            Some(leaves),
        )
        .await?;
        if history.leaves() == h {
            let batch = history.stage(None, &record.digest);
            history = history.apply(&batch).await?;
        }
        if (history.leaves(), history.root()?) != (record.history_leaves, record.history_root)
            || history.leaves() != leaves
        {
            return Err(corrupt(format!(
                "history MMR is at neither block {h} nor its parent"
            )));
        }

        // 2. QMDB: at r_h, or at h − 1 and re-apply h's batch from the WAL.
        if state.root() != record.state_root {
            let at_parent = h
                .checked_sub(1)
                .and_then(|p| blocks.get(&(p, header.parent)))
                .is_some_and(|(parent, _)| scheme1(&state.root()) == parent.state_root);
            if !at_parent {
                return Err(corrupt(format!(
                    "state is at neither block {h} nor its parent"
                )));
            }
            let batch = state.stage(None, &block.changes).await?;
            if batch.root() != record.state_root {
                return Err(corrupt(format!(
                    "block {h}'s WAL changes give another state root"
                )));
            }
            state = state.apply(batch).await?;
        }
        if state.root() != record.state_root || scheme1(&state.root()) != header.state_root {
            return Err(corrupt(format!(
                "state root differs from block {h}'s header"
            )));
        }

        // 3. Replay certified blocks above h, then commit the finalized ones.
        let header = *header;
        let mut store = Self::assemble(state, history, boundary, wal, header);
        for ((height, _), (_, block)) in blocks.into_iter().filter(|((height, _), _)| *height > h) {
            match store.execute(&block).await? {
                Ok(p) => {
                    store.pending.insert((height, p.header.digest), p);
                }
                // A descendant of a sibling that was never committed.
                Err(Reject::UnknownParent) => {}
                Err(r) => return Err(corrupt(format!("WAL block at {height} fails: {r:?}"))),
            }
        }
        let known: BTreeSet<Digest> = store.pending.keys().map(|(_, d)| *d).collect();
        store.finalized = finalized.intersection(&known).copied().collect();
        // 4. Publish: the handle exists only once `open` returns.
        Ok((store.advance().await?, BTreeMap::new()))
    }

    fn assemble(
        state: State<E, T, S>,
        history: History<E, S>,
        boundary: BoundaryStore<E>,
        wal: Wal<E>,
        applied: Header,
    ) -> Self {
        Self {
            state,
            history,
            boundary,
            wal,
            applied,
            published: Published(Arc::new(RwLock::new(Tip { header: applied }))),
            pending: BTreeMap::new(),
            pending_bytes: 0,
            finalized: BTreeSet::new(),
            #[cfg(test)]
            hooks: Default::default(),
        }
    }
}
