//! Proof inputs, copied out of the store in one read at the published tip (storage spec P1, P4,
//! M4, R2, R3). The store is single-owner: these reads borrow it and G2 owns it, so a read never
//! sees a commit half done, and a job that owns its copies is unaffected by later commits or
//! pruning.

use super::{Error, Header, Retained, Store};
use crate::{
    history,
    state::{
        self, AbsentProof, Family, Key, Offer, Op, PresentProof, QmdbError, Record, Value,
        record_key,
    },
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::{
    qmdb::sync::{Request, Source, source},
    translator::OrderedTranslator,
};

/// The requested data is no longer, or not yet, available: answered `expired` (P2, P4). Never
/// corruption.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Expired;

/// What a state proof is built from (P1, wallet-trust S1).
#[derive(Clone, Debug)]
pub struct StateInputs {
    /// The published tip's header bytes: the header the proof is sent with.
    pub anchor: Vec<u8>,
    /// The canonical root the proof is against; scheme1 of it is the anchor's `state_root`.
    pub qmdb_root: Digest,
    pub evidence: StateEvidence,
}

#[derive(Clone, Debug)]
pub enum StateEvidence {
    Present(PresentProof, Value),
    Absent(AbsentProof),
}

/// What a receipt proof is built from (P4, wallet-trust H1).
#[derive(Clone, Debug)]
pub struct ReceiptInputs {
    /// The published tip t's header bytes: the anchor.
    pub anchor: Vec<u8>,
    /// The requested block's header bytes and receipts.
    pub block: Retained,
    /// Below t only (kind 1): the block's leaf proved in the history MMR at size t (M4).
    pub history: Option<history::Proof>,
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// The inputs of a state proof for `account` at the published tip (P1).
    pub async fn state_inputs(&self, account: &Key) -> Result<StateInputs, Error> {
        let anchor = self.anchor().await?;
        let key = record_key(Record::Balance, account);
        // CW answers `KeyNotFound` exactly when the key holds no current value.
        let evidence = match self.state.prove_present(&key).await {
            Ok((proof, value)) => StateEvidence::Present(proof, value),
            Err(state::Error::Qmdb {
                source: QmdbError::KeyNotFound,
                ..
            }) => StateEvidence::Absent(self.state.prove_absent(&key).await?),
            Err(e) => return Err(e.into()),
        };
        Ok(StateInputs {
            anchor,
            qmdb_root: self.state.root(),
            evidence,
        })
    }

    /// The inputs of a receipt proof for the block at `height`, anchored at the published tip
    /// (P4).
    pub async fn receipt_inputs(
        &self,
        height: u64,
    ) -> Result<Result<ReceiptInputs, Expired>, Error> {
        let tip = self.applied.height;
        if height > tip {
            return Ok(Err(Expired));
        }
        let Some(block) = self.retained_at(height).await? else {
            if self.archive.floor().is_some_and(|f| height >= f) {
                return Err(Error::Corrupt(format!(
                    "the retained-block archive does not hold block {height}, between its floor and the tip"
                )));
            }
            return Ok(Err(Expired));
        };
        // Kind 0: the tip is its own anchor. Kind 1: proved at the tip's size (M4).
        let (anchor, history) = if height == tip {
            (block.header.clone(), None)
        } else {
            match self.history.proof(tip, height).await {
                Ok(proof) => (self.anchor().await?, Some(proof)),
                Err(history::Error::Unavailable { .. }) => return Ok(Err(Expired)),
                Err(e) => return Err(e.into()),
            }
        };
        Ok(Ok(ReceiptInputs {
            anchor,
            block,
            history,
        }))
    }

    /// Y6.2: whether a peer's state `request` names state this member holds: its size is one of
    /// a retained committed block's (a commit boundary of this state; the sizes record), and its
    /// start is below it and at or above the oldest operation the log keeps. Only then is it served, and an
    /// error serving it is the member's own. Read with the store, so a prune cannot come between
    /// this check and the serve (it needs the store exclusively).
    pub async fn holds_request(&self, request: &Request<Family>) -> Result<bool, Error> {
        let (size, start) = (*request.size(), *request.start());
        if start >= size || start < self.state.retained().start {
            return Ok(false);
        }
        let floor = self.archive.floor().unwrap_or(u64::MAX);
        let held = self.archive.sizes_held();
        let (mut low, mut high) = (held.start.max(floor), held.end);
        let high_bound = self.applied.height.saturating_add(1);
        high = high.min(high_bound);
        // Sizes strictly increase with height: each block's commit adds a commit operation.
        while low < high {
            let middle = low + (high - low) / 2;
            let Some(at) = self.archive.size_at(middle).await? else {
                return Err(Error::Corrupt(format!(
                    "the state sizes record lost height {middle}, which it holds"
                )));
            };
            match at.cmp(&size) {
                core::cmp::Ordering::Equal => return Ok(true),
                core::cmp::Ordering::Less => low = middle + 1,
                core::cmp::Ordering::Greater => high = middle,
            }
        }
        Ok(false)
    }

    /// Block `height` for a backfill reply (Y6.4): `None` above the published tip or below the
    /// archive's durable floor; a block missing between them is corruption (R3), as for receipt
    /// proofs.
    pub async fn backfill_block(&self, height: u64) -> Result<Option<Retained>, Error> {
        // Below the floor nothing is held, even a block an interrupted prune left (R3).
        if height > self.applied.height || self.archive.floor().is_some_and(|f| height < f) {
            return Ok(None);
        }
        match self.retained_at(height).await? {
            Some(block) => Ok(Some(block)),
            None => Err(Error::Corrupt(format!(
                "the retained-block archive does not hold block {height}, between its floor and the tip"
            ))),
        }
    }

    /// The archive's block at `height`, as proof inputs see it.
    async fn retained_at(&self, height: u64) -> Result<Option<Retained>, Error> {
        #[cfg(test)]
        if self.hooks.hide_retained == Some(height) {
            return Ok(None);
        }
        self.archive.get(height).await
    }

    /// The published tip's header bytes. The archive always holds the tip (R3).
    async fn anchor(&self) -> Result<Vec<u8>, Error> {
        let tip = self.applied.height;
        match self.retained_at(tip).await? {
            Some(block) => Ok(block.header),
            None => Err(Error::Corrupt(format!(
                "the retained-block archive does not hold the tip, block {tip}"
            ))),
        }
    }
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// Y6.1: the published tip's header and the sync offer at it, read together.
    pub async fn sync_offer(&self) -> Result<(Header, Offer), Error> {
        Ok((self.applied, self.state.offer().await?))
    }
}

/// Y6.2: a store serves CW's sync requests from its committed state, so a store shared under
/// its lock (`Arc<AsyncRwLock<Option<Store>>>`) is a source through CW's own wrappers.
impl<E, T, S> Source for Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = QmdbError;

    async fn serve(&self, request: Request<Family>) -> source::Result<Self> {
        self.state.serve(request).await
    }
}
