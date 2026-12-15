//! Y5: the handover from synced stores to a normal [`Store`]. The node syncs the state (Y1)
//! through the handover, so into its own directory, fills the archive by backfill (Y3) and the
//! history from pins (Y2), then writes X's synced boundary entry, the boundary record and,
//! last, the configuration ID; the store then opens through G4. A stop anywhere before the ID
//! leaves a directory that refuses to open, and the handover is redone.

use super::{
    Boundary, Error, Header, Kept, Retained, Store,
    archive::BlockArchive,
    backfill::{Backfill, BackfillReject},
    block_digest, decode_header,
    disk::{BoundaryStore, Wal},
    retention,
};
use crate::{
    history::{History, SyncFailure, SyncReject, Target},
    state::{Family, Layout, Op, Peer, Staging, State, SyncError},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::{qmdb::sync::Source, translator::OrderedTranslator};
use kestrel_consensus::finalization::finalized_block;

/// The most blocks a handover keeps, X.height − b + 1 (storage spec Y5 step 8, Limits): CW's
/// archive index is the one part of its heap that grows with the span.
pub const SPAN_MAX: u64 = 1 << 22;

/// Every partition a handover writes, after the node's prefix (Y5 step 0): the state's, the
/// archive's, the history's, the WAL's and the boundary record's, then the configuration
/// partition with the stale marker, last, so a crash part-way leaves the marker stale. CW's
/// journals derive the `_data`, `_offsets`, `-blobs` and `-metadata` names from Kestrel's, and
/// still read a legacy partition under the bare name.
const PARTITIONS: [&str; 20] = [
    "state-merkle",
    "state-log_data",
    "state-log_offsets",
    "state-log_offsets-blobs",
    "state-log_offsets-metadata",
    "state-grafted",
    "archive-sections",
    "archive-keys",
    "archive-values",
    "archive-floor",
    "history-nodes",
    "history-nodes-blobs",
    "history-nodes-metadata",
    "history-pins",
    "state-sizes",
    "state-sizes-blobs",
    "state-sizes-metadata",
    "wal",
    "boundary",
    "state-config",
];

/// The points a handover crash test stops at, after each durable step.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Backfilled,
    History,
    Leaf,
    Wal,
    Boundary,
    Id,
}

/// A handover in progress in one data directory: its state synced to X (Y5 step 1) and its
/// archive backfilled from X down to b (step 2).
pub struct Handover<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    context: E,
    layout: Layout<T, S>,
    x: Header,
    b: u64,
    archive: BlockArchive<E>,
    backfill: Backfill,
    /// Synced by [`Handover::sync_state`] only, so always this directory's.
    state: Option<State<E, T, S>>,
    #[cfg(test)]
    pub(crate) stop: Option<Step>,
    /// Runs at every step, before any stop: fault injection and memory measurement.
    #[cfg(test)]
    pub(crate) hook: Option<Box<dyn Fn(Step) + Send + Sync>>,
}

/// What one backfill response did.
pub enum Backfilled<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Written to the archive and synced.
    Accepted(Handover<E, T, S>),
    /// Refused whole, nothing written: the peer is dropped (Y3).
    Refused(Handover<E, T, S>, BackfillReject),
}

/// How [`Handover::finish`] ended without a local error.
pub enum Finished<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// The store, opened through G4 at X.
    Open(Store<E, T, S>),
    /// The peer's pins were refused (Y2.3): the peer is dropped, and `finish` is called again
    /// with another peer's.
    Refused(Handover<E, T, S>, SyncReject),
}

fn corrupt(what: String) -> Error {
    Error::Corrupt(what)
}

impl<E, T, S> Handover<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Starts or resumes a handover to X, already verified through its certificate, keeping
    /// blocks from b, at most [`SPAN_MAX`] of them. Refuses a directory that holds a
    /// configuration ID: it opens through G4. Refuses b above what R3 keeps below X under
    /// `kept` (V2's window in production; Y2).
    ///
    /// What an earlier attempt left is reused only under this binary's staging marker. A stale
    /// one removes every partition a handover writes, unread; data with no marker are refused
    /// (`NotFresh`). The marker is then written (Y5 step 0). The archive's held run is reused
    /// only if it is this X's and b's (Y5 step 2); anything else in the archive is destroyed.
    pub async fn begin(
        context: E,
        layout: &Layout<T, S>,
        x: Header,
        b: u64,
        kept: Kept,
    ) -> Result<Self, Error> {
        // Y2: b keeps R3's window below X (V2's in production), or 0 near genesis.
        if b > retention(b, x.height, kept).b {
            return Err(Error::Handover("b is inside R3's kept window at X"));
        }
        // Y5 step 8: the span bounds the archive index, the one part of the heap that grows.
        if x.height - b >= SPAN_MAX {
            return Err(Error::Handover("the span is over SPAN_MAX"));
        }
        let prefix = &layout.prefix;
        match State::<E, T, S>::staging(context.child("config"), layout).await? {
            Staging::Ours => {}
            Staging::Stale => {
                remove_leftovers(&context, prefix).await?;
                State::<E, T, S>::mark_staging(context.child("marker"), layout).await?;
            }
            // Data without a marker were never a handover's: refused, never removed.
            Staging::Missing => {
                if holds_data(&context, prefix).await? {
                    return Err(Error::NotFresh);
                }
                State::<E, T, S>::mark_staging(context.child("marker"), layout).await?;
            }
        }
        let mut archive = BlockArchive::init(context.child("archive"), prefix).await?;
        let backfill = match held_run(&archive, &x, b).await? {
            Some(backfill) => backfill,
            None => {
                if !archive.is_empty() {
                    archive.destroy().await?;
                    archive = BlockArchive::init(context.child("archive_again"), prefix).await?;
                }
                archive = archive.set_floor(b).await?;
                Backfill::new(&x, b)
            }
        };
        Ok(Self {
            context,
            layout: layout.clone(),
            x,
            b,
            archive,
            backfill,
            state: None,
            #[cfg(test)]
            stop: None,
            #[cfg(test)]
            hook: None,
        })
    }

    /// Y5 step 0's refusal, read-only, before any peer is asked (D-5): data without this
    /// binary's staging marker were never a handover's (`NotFresh`). An empty directory, or one
    /// under a marker, may begin; `begin` handles a stale marker.
    pub async fn may_begin(context: &E, layout: &Layout<T, S>) -> Result<(), Error>
    where
        E: Supervisor,
    {
        let staging = State::<E, T, S>::staging(context.child("config"), layout).await?;
        if staging == Staging::Missing && holds_data(context, &layout.prefix).await? {
            return Err(Error::NotFresh);
        }
        Ok(())
    }

    /// Y5 step 1: syncs the state to X's `state_root` (Y1) into this handover's directory,
    /// from `peer`'s offer and source; a refused offer is `SyncError::Refused`, and this is
    /// called again with another. The state is never passed in, so the ID can only stamp a
    /// directory whose state was synced here. A state synced earlier is closed first, and CW's
    /// sync reuses what it holds.
    pub async fn sync_state<P>(&mut self, peer: Peer<P>) -> Result<(), SyncError>
    where
        E: Clock + Supervisor,
        P: Source<Family = Family, Op = Op, Digest = Digest> + 'static,
    {
        self.state = None;
        let context = self.context.child("state");
        let state = State::sync(context, &self.layout, &self.x.state_root, peer).await?;
        self.state = Some(state);
        Ok(())
    }

    /// The next height the backfill wants, or `None` once the archive holds b … X.height.
    pub fn next(&self) -> Option<u64> {
        self.backfill.next()
    }

    /// Y3 and Y5 step 2: checks one response and writes it to the archive, synced.
    pub async fn backfill(mut self, blocks: Vec<Retained>) -> Result<Backfilled<E, T, S>, Error> {
        let accepted = match self.backfill.accept(blocks) {
            Ok(accepted) => accepted,
            Err(reject) => return Ok(Backfilled::Refused(self, reject)),
        };
        let blocks = accepted
            .into_iter()
            .map(|(header, block)| (header.height, header.digest, block))
            .collect();
        self.archive = self.archive.put_all(blocks).await?;
        self.stop_at(Step::Backfilled)?;
        Ok(Backfilled::Accepted(self))
    }

    /// Y5 steps 3–7, once the state is synced and the backfill complete: the history from
    /// `pins` and the archive, X's synced entry with `finalization`, X's verified finalization,
    /// the boundary record and the configuration ID last; then G4.
    pub async fn finish(
        mut self,
        pins: Vec<Digest>,
        finalization: Vec<u8>,
    ) -> Result<Finished<E, T, S>, Error> {
        // The node's own mistakes, refused before anything is written.
        if finalized_block(&finalization) != Some(self.x.digest) {
            return Err(Error::Handover("the finalization does not name X"));
        }
        let Some(state_root) = self.state.as_ref().map(State::root) else {
            return Err(Error::Handover("the state is not synced"));
        };
        if self.backfill.next().is_some() {
            return Err(Error::Handover("the backfill is not complete"));
        }

        // 3. The history from the pins at b, their count checked before the archive is read,
        // then the digests of b … X.height − 1 streamed from the archive in bounded chunks,
        // then X's own leaf.
        let target = Target {
            height: self.x.height,
            history_root: self.x.history_root,
        };
        let context = self.context.child("history");
        let (prefix, strategy) = (&self.layout.prefix, self.layout.strategy.clone());
        let started = History::sync_from(context, prefix, strategy, target, self.b, pins);
        let mut sync = match started.await {
            Ok(sync) => sync,
            Err(SyncFailure::Peer(reject)) => return Ok(Finished::Refused(self, reject)),
            Err(SyncFailure::Local(e)) => return Err(e.into()),
        };
        let mut height = self.b;
        while sync.room() > 0 {
            let mut chunk = Vec::with_capacity(sync.room());
            for _ in 0..sync.room() {
                chunk.push(block_digest(&self.held(height).await?.header));
                height += 1;
            }
            sync = sync.append(&chunk).await?;
        }
        let history = match sync.finish().await {
            Ok(history) => history,
            Err(SyncFailure::Peer(reject)) => return Ok(Finished::Refused(self, reject)),
            Err(SyncFailure::Local(e)) => return Err(e.into()),
        };
        self.stop_at(Step::History)?;
        let batch = history.stage(None, &self.x.digest);
        let history = history.apply(&batch).await?;
        self.stop_at(Step::Leaf)?;
        // X's state size, the sizes record's first (Y6.2).
        let size = self.state.as_ref().map_or(0, |state| state.retained().end);
        let context = self.context.child("sizes");
        self.archive = self
            .archive
            .start_sizes(context, &self.layout.prefix, self.x.height, size)
            .await?;

        // 4. X's synced boundary entry, in a WAL replaced whole and unread: an earlier attempt
        // may have left a section, even one with no frame, or a frame that does not decode.
        let x_block = self.held(self.x.height).await?;
        let prefix = &self.layout.prefix;
        Wal::remove(&self.context, prefix).await?;
        let (wal, _) = Wal::init(self.context.child("wal"), prefix, u64::MAX).await?;
        let wal = wal
            .append_synced(self.x.height, x_block, finalization)
            .await?;
        self.stop_at(Step::Wal)?;

        // 5. The boundary record for X. CW's state sync leaves its database durable.
        let record = Boundary {
            height: self.x.height,
            digest: self.x.digest,
            state_root,
            history_leaves: history.leaves(),
            history_root: history.root()?,
        };
        let boundary = BoundaryStore::init(self.context.child("boundary"), &self.layout.prefix)
            .await?
            .put(record)
            .await?;
        self.stop_at(Step::Boundary)?;

        // 6. The configuration ID, last; 7. G4, like any restart.
        drop((history, wal, boundary));
        self.state = None;
        State::<E, T, S>::record_id(self.context.child("config_write"), &self.layout).await?;
        self.stop_at(Step::Id)?;
        let Self {
            context,
            layout,
            archive,
            ..
        } = self;
        drop(archive);
        let store = Store::open(context.child("open"), &layout).await?;
        Ok(Finished::Open(store))
    }

    /// Block `height` of the backfilled run; missing, it is corruption.
    async fn held(&self, height: u64) -> Result<Retained, Error> {
        self.archive.get(height).await?.ok_or_else(|| {
            corrupt(format!(
                "the retained-block archive lost block {height} during the handover"
            ))
        })
    }

    /// Stops here if a crash test asked to.
    fn stop_at(&self, step: Step) -> Result<(), Error> {
        #[cfg(test)]
        {
            if let Some(hook) = &self.hook {
                hook(step);
            }
            if self.stop == Some(step) {
                return Err(Error::HandoverStopped(step));
            }
        }
        let _ = step;
        Ok(())
    }
}

/// Y5 step 0: removes every partition a handover writes, whole and unread, each durably before
/// the next. As in CW's own `destroy`, a missing partition is already removed.
async fn remove_leftovers<E: commonware_storage::Context>(
    context: &E,
    prefix: &str,
) -> Result<(), Error> {
    for suffix in PARTITIONS {
        let partition = format!("{prefix}-{suffix}");
        match context.remove(&partition, None).await {
            Ok(()) | Err(commonware_runtime::Error::PartitionMissing(_)) => {}
            Err(source) => {
                let op = "remove the handover's leftover partition";
                return Err(Error::Partition {
                    op,
                    partition,
                    source,
                });
            }
        }
    }
    Ok(())
}

/// Whether any partition a handover writes, besides the configuration partition, holds a blob.
/// Listing opens nothing.
async fn holds_data<E: commonware_storage::Context>(
    context: &E,
    prefix: &str,
) -> Result<bool, Error> {
    for suffix in &PARTITIONS[..PARTITIONS.len() - 1] {
        let partition = format!("{prefix}-{suffix}");
        match context.scan(&partition).await {
            Ok(blobs) if blobs.is_empty() => {}
            Ok(_) => return Ok(true),
            Err(commonware_runtime::Error::PartitionMissing(_)) => {}
            Err(source) => {
                let op = "list the handover's partition";
                return Err(Error::Partition {
                    op,
                    partition,
                    source,
                });
            }
        }
    }
    Ok(false)
}

/// The backfill that resumes a held run k … X.height for this X and b, or `None` if the
/// archive holds anything else (Y5 step 2). The top entry is keyed by X's digest, and every
/// entry was written at its own header's height, so the run ends at X.
async fn held_run<E: commonware_storage::Context>(
    archive: &BlockArchive<E>,
    x: &Header,
    b: u64,
) -> Result<Option<Backfill>, Error> {
    let (Some(k), Some(top)) = (archive.first(), archive.last()) else {
        return Ok(None);
    };
    let ours = archive.floor() == Some(b)
        && archive.held_through(k) == Some(top)
        && archive.has_at(top, &x.digest).await?;
    if !ours {
        return Ok(None);
    }
    let lowest = archive
        .get(k)
        .await?
        .ok_or_else(|| corrupt(format!("the retained-block archive lost block {k}")))?;
    let header = decode_header(&lowest.header)
        .map_err(|r| corrupt(format!("retained block {k} does not decode: {r:?}")))?;
    Ok(Some(Backfill::resume(
        (k > b).then(|| (k - 1, header.parent)),
        b,
    )))
}
