//! Y5: the handover from synced stores to a normal [`Store`]. The node fills the archive by
//! backfill (Y3) and the history from pins (Y2), then writes X's synced boundary entry, the
//! boundary record and, last, the configuration ID; the store then opens through G4. A stop
//! anywhere before the ID leaves a directory that refuses to open, and the handover is redone.

use super::{
    Error, Header, Retained, Store,
    archive::BlockArchive,
    backfill::{Backfill, BackfillReject},
};
use crate::{
    history::SyncReject,
    state::{Layout, State},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;

/// The points a handover crash test stops at, after each durable step.
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Step {
    Backfilled,
    History,
    Leaf,
    Wal,
    Boundary,
    Id,
}

/// A handover in progress: the archive being backfilled from X down to b (Y5 step 2).
pub struct Handover<E: commonware_storage::Context + Spawner> {
    context: E,
    prefix: String,
    x: Header,
    b: u64,
    archive: BlockArchive<E>,
    backfill: Backfill,
    #[cfg(test)]
    pub(crate) stop: Option<Step>,
}

/// What one backfill response did.
pub enum Backfilled<E: commonware_storage::Context + Spawner> {
    /// Written to the archive and synced.
    Accepted(Handover<E>),
    /// Refused whole, nothing written: the peer is dropped (Y3).
    Refused(Handover<E>, BackfillReject),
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
    Refused(Handover<E>, State<E, T, S>, SyncReject),
}

impl<E> Handover<E>
where
    E: commonware_storage::Context + Spawner,
{
    /// Starts or resumes a handover to X, already verified through its certificate, keeping
    /// blocks from b. Refuses a directory that holds a configuration ID: it opens through G4.
    pub async fn begin<T: OrderedTranslator, S: Strategy>(
        context: E,
        layout: &Layout<T, S>,
        x: Header,
        b: u64,
    ) -> Result<Self, Error> {
        let _ = (context, layout, x, b);
        Err(Error::Handover("not built yet"))
    }

    /// The next height the backfill wants, or `None` once the archive holds b … X.height.
    pub fn next(&self) -> Option<u64> {
        self.backfill.next()
    }

    /// Y3 and Y5 step 2: checks one response and writes it to the archive, synced.
    pub async fn backfill(self, blocks: Vec<Retained>) -> Result<Backfilled<E>, Error> {
        let _ = blocks;
        Err(Error::Handover("not built yet"))
    }

    /// Y5 steps 3–7, once the backfill is complete: the history from `pins` and the archive,
    /// X's synced entry, the boundary record and the configuration ID last; then G4.
    pub async fn finish<T: OrderedTranslator, S: Strategy>(
        self,
        layout: &Layout<T, S>,
        state: State<E, T, S>,
        pins: Vec<Digest>,
    ) -> Result<Finished<E, T, S>, Error> {
        let _ = (
            layout,
            state,
            pins,
            &self.context,
            &self.prefix,
            self.x,
            self.b,
        );
        let _ = &self.archive;
        Err(Error::Handover("not built yet"))
    }
}
