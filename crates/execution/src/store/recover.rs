//! Creating a node's storage from genesis, and G4's restart.

use super::{
    Block, Error, Header, Pending, Published, Reject, Retained, Store, Tip,
    archive::BlockArchive,
    block::Kind,
    commit::{check_roots, check_size, reject_changes},
    decode_header,
    disk::{BoundaryStore, Wal},
    recent::Index,
};
use crate::{
    genesis,
    history::{self, History},
    receipts,
    state::{Layout, State, scheme1},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::sync::RwLock;
use kestrel_protocol::genesis::Genesis;
use std::{collections::BTreeMap, sync::Arc};

/// The durable stores `assemble` takes.
type Stores<E, T, S> = (
    State<E, T, S>,
    History<E, S>,
    BoundaryStore<E>,
    Wal<E>,
    BlockArchive<E>,
);

/// Every store, opened in an empty data directory.
struct Fresh<E: commonware_storage::Context + Spawner, T: OrderedTranslator, S: Strategy> {
    state: State<E, T, S>,
    history: History<E, S>,
    boundary: BoundaryStore<E>,
    wal: Wal<E>,
    archive: BlockArchive<E>,
}

impl<E, T, S> Fresh<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Opens every store, refusing a directory where any holds data.
    async fn open(context: &E, layout: &Layout<T, S>) -> Result<Self, Error> {
        let prefix = &layout.prefix;
        let state = State::fresh(context.child("state"), layout).await?;
        let history =
            History::init(context.child("history"), prefix, layout.strategy.clone()).await?;
        let boundary = BoundaryStore::init(context.child("boundary"), prefix).await?;
        let (wal, _) = Wal::init(context.child("wal"), prefix, u64::MAX).await?;
        let archive = BlockArchive::init(context.child("archive"), prefix).await?;
        if history.leaves() != 0
            || boundary.get().is_some()
            || !wal.is_empty()
            || !archive.is_empty()
        {
            return Err(Error::NotFresh);
        }
        Ok(Self {
            state,
            history,
            boundary,
            wal,
            archive,
        })
    }
}

fn corrupt(what: impl Into<String>) -> Error {
    Error::Corrupt(what.into())
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Creates every store in an empty data directory from the genesis body's bytes (execution
    /// spec, Genesis state; protocol spec, Genesis). It decodes them (P5's body checks, P2's
    /// bounds) and admits the committee (W1) before touching storage, then builds the genesis
    /// state and header and commits height 0 through G1–G3 like any other block. The storage
    /// configuration ID is written last, so a stop part-way leaves nothing that opens (Q1).
    pub async fn create(context: E, layout: &Layout<T, S>, genesis: &[u8]) -> Result<Self, Error> {
        let genesis = &Genesis::decode(genesis)
            .map_err(|e| Error::Genesis(genesis::GenesisError::Body(e)))?;
        genesis::admit(genesis).map_err(Error::Genesis)?;
        let changes = genesis::changes(genesis);
        let fresh = Fresh::open(&context, layout).await?;
        let state_root = match fresh.state.stage(None, &changes).await {
            Ok(batch) => batch.root(),
            Err(e) => return Err(Error::BadGenesis(reject_changes(e)?)),
        };
        let header = genesis::header(genesis, scheme1(&state_root), fresh.history.root()?);
        let block = Block {
            header: header.encode().to_vec(),
            changes,
            receipts: Vec::new(),
        };
        Self::commit_genesis(context, layout, fresh, block).await
    }

    /// Creates every store from a genesis block already executed elsewhere: S4's synthetic
    /// genesis sets (M1 PR 2 plan, D-3).
    #[cfg(any(test, feature = "test-utils"))]
    pub async fn create_executed(
        context: E,
        layout: &Layout<T, S>,
        genesis: Block,
    ) -> Result<Self, Error> {
        let fresh = Fresh::open(&context, layout).await?;
        Self::commit_genesis(context, layout, fresh, genesis).await
    }

    /// Commits the genesis block into freshly created stores, then records the configuration ID.
    async fn commit_genesis(
        context: E,
        layout: &Layout<T, S>,
        fresh: Fresh<E, T, S>,
        genesis: Block,
    ) -> Result<Self, Error> {
        let Fresh {
            state,
            history,
            boundary,
            wal,
            archive,
        } = fresh;
        let header = decode_header(&genesis.header).map_err(Error::BadGenesis)?;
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
            block: genesis,
            state: state_batch,
            history_next: history::batch_root(&history_batch)?,
            history: history_batch,
        };

        let config = context.child("config_write");
        let archive = archive.set_floor(0).await?.set_origin(0).await?;
        let store = Self::assemble(
            &context,
            (state, history, boundary, wal, archive),
            Index::default(),
            header,
        );
        let store = store.commit(pending).await?;
        State::record_id(config, layout).await?;
        Ok(store)
    }

    /// Reopens storage after any stop (G4): recovers the stores to the boundary record, redoing
    /// at most its block's commit, removes an uncommitted block above it, and only then
    /// publishes. It takes nothing from consensus: marshal delivers every finalized block above
    /// the boundary again (G5).
    pub async fn open(context: E, layout: &Layout<T, S>) -> Result<Self, Error> {
        let prefix = &layout.prefix;
        // Checks the configuration ID before any database opens (Q1). QMDB rewinds to its last
        // committed batch, which is never past the boundary: it commits after the record.
        let mut state = State::open(context.child("state"), layout).await?;
        let boundary = BoundaryStore::init(context.child("boundary"), prefix).await?;
        let record = boundary
            .get()
            .ok_or_else(|| corrupt("no boundary record"))?;
        let h = record.height;
        let leaves = h
            .checked_add(1)
            .ok_or_else(|| corrupt("boundary height overflows"))?;
        let (wal, replay) = Wal::init(context.child("wal"), prefix, h).await?;
        let at = replay
            .tip
            .filter(|at| at.header.digest == record.digest)
            .ok_or_else(|| {
                corrupt(format!(
                    "block {h} of the boundary record is not in the WAL"
                ))
            })?;
        let (kind, header) = (at.kind, at.header);
        // AP6: the finalization of the synced entry X's handover wrote, while the WAL holds it.
        // At the boundary's parent it must be that parent's.
        let synced = match (kind, &replay.parent) {
            (Kind::Synced, _) => Some(at.finalization),
            (_, Some(parent)) if parent.kind == Kind::Synced => {
                if parent.header.digest != header.parent {
                    return Err(corrupt(format!(
                        "the synced entry at height {} is not block {h}'s parent",
                        parent.header.height
                    )));
                }
                Some(parent.finalization.clone())
            }
            _ => None,
        };
        let (_, block) = wal.get(h, at.offset).await?;
        // Step 3 may rewrite the archive's entry from this frame: its receipts must be h's.
        if receipts::root(&block.receipts) != header.receipts_root {
            return Err(corrupt(format!(
                "block {h}'s WAL receipts are not its header's"
            )));
        }

        // 1. The history MMR, opened whole: a complete leaf past h + 1, which no G2 step writes,
        // is seen rather than truncated away. Commonware recovers a torn tail to the last
        // complete leaf, so h's leaf is either there or re-appended.
        let mut history =
            History::init(context.child("history"), prefix, layout.strategy.clone()).await?;
        if history.leaves() == h {
            let batch = history.stage(None, &record.digest);
            history = history.apply(&batch).await?;
        }
        if history.leaves() != leaves {
            return Err(corrupt(format!(
                "history MMR holds {} leaves; block {h} needs {h} or {leaves}",
                history.leaves()
            )));
        }
        if history.root()? != record.history_root || record.history_leaves != leaves {
            return Err(corrupt(format!(
                "history MMR root differs from block {h}'s boundary record"
            )));
        }

        // 2. QMDB: at r_h, or at h − 1 and re-apply h's batch from the WAL. A synced boundary
        // entry (Y5) is never re-applied: the state must already be at r_h.
        if state.root() != record.state_root {
            if kind == Kind::Synced {
                return Err(corrupt(format!(
                    "block {h}'s synced boundary entry is never re-applied, and the state is not at its root"
                )));
            }
            let at_parent = replay.parent.as_ref().is_some_and(|parent| {
                parent.header.digest == header.parent
                    && scheme1(&state.root()) == parent.header.state_root
            });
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

        // 3. The retained-block archive (R3): a floor at or below h, nothing above h, h's entry
        // under its digest and as the WAL holds it (rewritten if a stop came before G2 step 4
        // finished), and every height from the floor through h.
        let mut archive = BlockArchive::init(context.child("archive"), prefix).await?;
        let floor = archive
            .floor()
            .ok_or_else(|| corrupt("no retained-block floor record"))?;
        // R3 always keeps the tip's parent, so the floor is at most h − 1 (0 at genesis).
        if floor > h.saturating_sub(1) {
            return Err(corrupt(format!(
                "the retained-block floor {floor} is above block {h}'s parent"
            )));
        }
        if archive.last().is_some_and(|last| last > h) {
            return Err(corrupt(format!(
                "the retained-block archive holds a block above {h}"
            )));
        }
        let retained = Retained {
            header: block.header,
            receipts: block.receipts,
        };
        match archive.get(h).await? {
            Some(entry) => {
                if entry != retained || !archive.has_at(h, &record.digest).await? {
                    return Err(corrupt(format!(
                        "the retained-block archive's block {h} differs from the WAL's"
                    )));
                }
            }
            None => archive = archive.put(h, record.digest, retained).await?,
        }
        if archive.held_through(floor) != Some(h) {
            return Err(corrupt(format!(
                "the retained-block archive has a hole between its floor {floor} and block {h}"
            )));
        }
        // h's state size, written after its archive entry: checked, or appended if a stop came
        // before (Y6.2).
        let archive = archive.record_size(h, state.retained().end).await?;
        archive.check_sizes(floor, h)?;

        // V2's index of committed headers, from the archive just checked (decision 0038).
        let recent = Index::rebuild(&archive, floor, h).await?;

        // 4. Both stores are at h: finish G2 step 5's pruning if a stop cut it short.
        let stores = (state, history, boundary, wal, archive);
        let mut store = Self::assemble(&context, stores, recent, header);
        store.synced = synced;
        store.wal = store.wal.prune(h.saturating_sub(1)).await?;

        // 5. A block at h + 1 whose commit stopped before its boundary record: it must extend
        // block h. Its removal is done before anything is appended; marshal delivers it again.
        if let Some(next) = replay.next {
            if next.parent != record.digest {
                return Err(corrupt(format!(
                    "WAL block {} at height {leaves} does not extend committed block {h}",
                    next.digest
                )));
            }
            store.wal = store
                .wal
                .remove_above(context.child("wal_rewind"), prefix, h)
                .await?;
        }

        // 6. Nothing from consensus. 7. Publish: the handle exists only once `open` returns.
        Ok(store)
    }

    fn assemble(
        context: &E,
        (state, history, boundary, wal, archive): Stores<E, T, S>,
        recent: Index,
        applied: Header,
    ) -> Self {
        Self {
            state,
            history,
            boundary,
            wal,
            archive,
            applied,
            published: Published(Arc::new(RwLock::new(Tip { header: applied }))),
            pending: BTreeMap::new(),
            recent,
            rebuilds: super::rebuild::Rebuilds::register(context),
            synced: None,
            #[cfg(any(test, feature = "test-utils"))]
            executions: Default::default(),
            #[cfg(test)]
            hooks: Default::default(),
        }
    }
}
