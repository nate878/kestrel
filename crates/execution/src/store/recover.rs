//! Creating a node's storage from genesis, and G4's restart.

use super::{
    Block, Error, Header, Pending, Published, Reject, Retained, Store, Tip,
    archive::BlockArchive,
    block::Kind,
    commit::{check_roots, check_size, reject_changes},
    decode_header,
    disk::{BoundaryStore, Wal},
};
use crate::{
    genesis,
    history::{self, History},
    state::{Layout, State, scheme1},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::sync::RwLock;
use kestrel_protocol::genesis::Genesis;
use std::{
    collections::{BTreeMap, BTreeSet},
    sync::Arc,
};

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
        let (wal, _) = Wal::init(context.child("wal"), prefix, 0, 0).await?;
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

/// The header of the WAL block in section `section`, which must be at that height.
fn decode_at(section: u64, bytes: &[u8]) -> Result<Header, Error> {
    let header = decode_header(bytes)
        .map_err(|r| corrupt(format!("WAL block in section {section}: {r:?}")))?;
    if header.height != section {
        return Err(corrupt(format!(
            "WAL block in section {section} is at height {}",
            header.height
        )));
    }
    Ok(header)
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
    /// genesis sets (M1 PR 2 plan, D-3; behind `test-utils` from 2d).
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
            state: state_batch,
            history_next: history::batch_root(&history_batch)?,
            history: history_batch,
            retained: Retained {
                header: genesis.header.clone(),
                receipts: genesis.receipts.clone(),
            },
        };

        let config = context.child("config_write");
        let archive = archive.set_floor(0).await?;
        let mut store = Self::assemble(state, history, boundary, wal, archive, header);
        store.wal = store.wal.append(0, genesis).await?;
        store = store.commit(pending).await?;
        State::record_id(config, layout).await?;
        Ok(store)
    }

    /// Reopens storage after any stop (G4): recovers both stores to the boundary record, resumes
    /// WAL pruning, replays the WAL's certified blocks above the boundary checking their lineage,
    /// commits those consensus reports in `finalized` (height to digest) in parent order, and
    /// only then publishes. Returns the finalized blocks above the boundary that the WAL does not
    /// hold: the caller delivers them (G5).
    pub async fn open(
        context: E,
        layout: &Layout<T, S>,
        finalized: &BTreeMap<u64, Digest>,
    ) -> Result<(Self, BTreeMap<u64, Digest>), Error> {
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
        let (wal, replay) = Wal::init(context.child("wal"), prefix, h.saturating_sub(1), h).await?;
        let mut near = BTreeMap::new();
        for (section, offset, _, bytes) in replay.near {
            let header = decode_at(section, &bytes)?;
            near.insert((header.height, header.digest), offset);
        }
        let offset = near.get(&(h, record.digest)).copied().ok_or_else(|| {
            corrupt(format!(
                "block {h} of the boundary record is not in the WAL"
            ))
        })?;
        let (kind, block) = wal.get(h, offset).await?;
        let header = decode_at(h, &block.header)?;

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
            let at_parent = match h.checked_sub(1) {
                Some(p) => match near.get(&(p, header.parent)) {
                    Some(&o) => {
                        let (_, parent) = wal.get(p, o).await?;
                        scheme1(&state.root()) == decode_at(p, &parent.header)?.state_root
                    }
                    None => false,
                },
                None => false,
            };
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

        // 4. Both stores are at h: finish G2 step 5's pruning if a stop cut it short.
        let mut store = Self::assemble(state, history, boundary, wal, archive, header);
        store.wal = store.wal.prune(h.saturating_sub(1)).await?;

        // 5. Replay certified blocks above h in height order. A block whose parent is the
        // committed block or a replayed one is executed again; one whose parent is a sibling of
        // a committed block, or a descendant of one, is stale; any other parent is missing.
        let mut stale: BTreeSet<(u64, Digest)> = near
            .into_keys()
            .filter(|&(height, digest)| height == h && digest != record.digest)
            .collect();
        for (section, offset) in replay.later {
            // `Wal::init` refused a synced entry here: every later block is executed (G4 step 5).
            let (_, block) = store.wal.get(section, offset).await?;
            let header = decode_at(section, &block.header)?;
            if store.pending.contains_key(&(section, header.digest)) {
                continue;
            }
            match store.execute(&block).await? {
                Ok(p) => {
                    store.pending.insert((section, header.digest), p);
                }
                Err(Reject::UnknownParent) if stale.contains(&(section - 1, header.parent)) => {
                    stale.insert((section, header.digest));
                }
                Err(r) => {
                    return Err(corrupt(format!(
                        "WAL block {} at height {section} fails: {r:?}",
                        header.digest
                    )));
                }
            }
        }

        // 6. Sort consensus's finalizations: committed, replayed, stale or not held.
        let mut unresolved = BTreeMap::new();
        for (&height, &digest) in finalized {
            let committed = if height == h {
                Some(record.digest)
            } else if height.checked_add(1) == Some(h) {
                Some(header.parent)
            } else {
                None
            };
            if height <= h {
                if committed.is_some_and(|d| d != digest) {
                    return Err(corrupt(format!(
                        "block {digest} finalized at height {height} conflicts with the committed chain"
                    )));
                }
            } else if store.pending.contains_key(&(height, digest)) {
                store.finalized.insert(digest);
            } else if stale.contains(&(height, digest)) {
                return Err(corrupt(format!(
                    "block {digest} finalized at height {height} is on a fork the committed chain left"
                )));
            } else {
                unresolved.insert(height, digest);
            }
        }
        // 7. Publish: the handle exists only once `open` returns.
        Ok((store.advance().await?, unresolved))
    }

    fn assemble(
        state: State<E, T, S>,
        history: History<E, S>,
        boundary: BoundaryStore<E>,
        wal: Wal<E>,
        archive: BlockArchive<E>,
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
            finalized: BTreeSet::new(),
            #[cfg(test)]
            hooks: Default::default(),
        }
    }
}
