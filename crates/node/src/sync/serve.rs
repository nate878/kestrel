//! Serving a sync (storage Y6, network C3; decision 0053, D-2): the producer of the sync
//! channel's Commonware resolver. It answers from the published store, read under its shared
//! lock, and from marshal's finalization of the tip.
//!
//! - **Bound:** at most [`SERVES_MAX`] requests are served at once, from all peers together.
//!   Beyond them, or before the store is published, the request is dropped and CW's engine
//!   sends its error reply, so the requester asks another peer (CW `resolver/src/p2p/engine.rs`,
//!   `handle_serve`). CW does not tell the producer the requesting peer; its per-peer rate
//!   (C1) holds each peer to one request every 62.5 ms.
//! - **No reply** for what the member does not hold: an offer without marshal's finalization
//!   of the tip (Y6's `busy`), a state request past or below what its database holds (Y6.2;
//!   [`not_held`]), pins outside the history's held range, blocks above the tip or below the
//!   archive's floor.
//! - **A local store error** while reading what the request names stops the node, through the
//!   receiver [`Serving::publish`] returns, as does a block missing between the archive's floor
//!   and the tip (R3): corruption is never a missing reply.

use super::key::{Blocks, Key, Pins, Tip, VALUE_MAX, block_size};
use crate::proofs::Shared;
use crate::start::Stop;
use crate::store::Fatal;
use bytes::Bytes;
use commonware_codec::{Encode as _, EncodeSize as _};
use commonware_parallel::Strategy;
use commonware_resolver::p2p::Producer;
use commonware_runtime::{Spawner, Supervisor};
use commonware_storage::{qmdb::sync::Source as _, translator::OrderedTranslator};
use commonware_utils::{channel::oneshot, sync::Mutex};
use core::sync::atomic::{AtomicUsize, Ordering};
use futures::future::BoxFuture;
use kestrel_execution::{history, state::QmdbError, store::Error};
use std::sync::Arc;

/// Sync requests served at once, from all peers together (network C3; decision 0053, D-2).
pub const SERVES_MAX: usize = 4;

/// Marshal's finalization at a height, encoded; `None` when marshal holds none.
pub type Lookup = Arc<dyn Fn(u64) -> BoxFuture<'static, Option<Vec<u8>>> + Send + Sync>;

/// What a published node serves from.
struct Served<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    store: Shared<E, T, S>,
    finalization: Lookup,
    halt: Arc<Mutex<Option<oneshot::Sender<Stop>>>>,
}

impl<E, T, S> Clone for Served<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    fn clone(&self) -> Self {
        Self {
            store: self.store.clone(),
            finalization: self.finalization.clone(),
            halt: self.halt.clone(),
        }
    }
}

/// The sync channel's producer. Clones share the published store and the count of serves.
pub struct Serving<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    context: Arc<E>,
    slot: Arc<Mutex<Option<Served<E, T, S>>>>,
    serving: Arc<AtomicUsize>,
}

impl<E, T, S> Clone for Serving<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    fn clone(&self) -> Self {
        Self {
            context: self.context.clone(),
            slot: self.slot.clone(),
            serving: self.serving.clone(),
        }
    }
}

impl<E, T, S> Serving<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    /// A producer with nothing to serve yet: every request gets CW's error reply. Each serve
    /// runs as a child task of `context`.
    pub fn new(context: E) -> Self {
        Self {
            context: Arc::new(context),
            slot: Arc::default(),
            serving: Arc::default(),
        }
    }

    /// Serves from `store` and marshal's `finalization` from now on. The receiver resolves
    /// with the first local store error a serve meets, which stops the node.
    pub fn publish(&self, store: Shared<E, T, S>, finalization: Lookup) -> oneshot::Receiver<Stop> {
        let (halt, halted) = oneshot::channel();
        *self.slot.lock() = Some(Served {
            store,
            finalization,
            halt: Arc::new(Mutex::new(Some(halt))),
        });
        halted
    }

    /// Serves in flight now (at most [`SERVES_MAX`]).
    pub fn in_flight(&self) -> usize {
        self.serving.load(Ordering::Acquire)
    }
}

/// One of the [`SERVES_MAX`] slots, returned when the serve ends however it ends.
struct Permit(Arc<AtomicUsize>);

impl Permit {
    fn take(serving: &Arc<AtomicUsize>) -> Option<Self> {
        serving
            .try_update(Ordering::AcqRel, Ordering::Acquire, |n| {
                (n < SERVES_MAX).then_some(n + 1)
            })
            .ok()
            .map(|_| Self(serving.clone()))
    }
}

impl Drop for Permit {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::AcqRel);
    }
}

impl<E, T, S> Producer for Serving<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    type Key = Key;

    fn produce(&mut self, key: Key) -> oneshot::Receiver<Bytes> {
        let (reply, receiver) = oneshot::channel();
        let Some(served) = self.slot.lock().clone() else {
            return receiver;
        };
        let Some(permit) = Permit::take(&self.serving) else {
            return receiver;
        };
        self.context.child("serve").spawn(move |_| async move {
            let _permit = permit;
            match answer(&served, key).await {
                Ok(Some(value)) => {
                    let _ = reply.send(value);
                }
                Ok(None) => {}
                Err(stop) => {
                    if let Some(halt) = served.halt.lock().take() {
                        let _ = halt.send(stop);
                    }
                }
            }
        });
        receiver
    }
}

/// Errors a peer's state request can cause on a sound database: a size past the database, a
/// start or commit pruned since, a size whose last operation is not a commit, a location past
/// CW's bounds. Any other error is the member's own (CW `qmdb/sync/source.rs`, `serve`).
pub(super) fn not_held(e: &QmdbError) -> bool {
    use commonware_storage::journal::Error as Journal;
    use commonware_storage::merkle::Error as Merkle;
    use commonware_storage::qmdb::Error as Qmdb;
    matches!(
        e,
        Qmdb::Merkle(
            Merkle::RangeOutOfBounds(_)
                | Merkle::ElementPruned(_)
                | Merkle::LocationOverflow(_)
                | Merkle::LeafOutOfBounds(_)
                | Merkle::InvalidSize(_)
                | Merkle::Empty
        ) | Qmdb::Journal(Journal::ItemPruned(_) | Journal::ItemOutOfRange(_))
            | Qmdb::OperationPruned(_)
            | Qmdb::HistoricalFloorPruned(_)
            | Qmdb::NotCommitBoundary(_)
            | Qmdb::BelowInactivityFloor(_)
            | Qmdb::NoRetainedCommit(_)
            | Qmdb::LocationOutOfBounds(_, _)
    )
}

fn read_error(e: impl core::fmt::Display) -> Stop {
    Stop::Fatal(Fatal(format!("a sync serve's store read: {e}")))
}

/// The value for `key`, `None` for no reply, or the local error that stops the node.
async fn answer<E, T, S>(served: &Served<E, T, S>, key: Key) -> Result<Option<Bytes>, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    let slot = served.store.read().await;
    // An empty slot is a failed commit, which stops the node by its own path.
    let Some(store) = slot.as_ref() else {
        return Ok(None);
    };
    let value = match key {
        Key::Offer => {
            let (header, offer) = store.sync_offer();
            let Some(tip) = store.retained(header.height).await.map_err(read_error)? else {
                return Err(Stop::Corrupt(format!(
                    "the retained-block archive does not hold the tip, block {}",
                    header.height
                )));
            };
            drop(slot);
            let Some(finalization) = (served.finalization)(header.height).await else {
                return Ok(None);
            };
            Tip {
                header: tip.header,
                offer,
                finalization,
            }
            .encode()
        }
        Key::State(request) => match store.serve(request).await {
            Ok((response, _)) => response.encode(),
            Err(e) if not_held(&e) => return Ok(None),
            Err(e) => return Err(read_error(e)),
        },
        // CW reads pins only below the history's leaf count; past it, nothing is held.
        Key::Pins(b) if b >= store.history().leaves() => return Ok(None),
        Key::Pins(b) => match store.history().pins(b).await {
            Ok(pins) => Pins(pins).encode(),
            Err(history::Error::Unavailable { .. }) => return Ok(None),
            Err(e) => return Err(read_error(Error::History(e))),
        },
        // R3: the archive holds every block from its floor to the tip; above the tip nothing.
        Key::Blocks { top, .. } if top > store.sync_offer().0.height => return Ok(None),
        Key::Blocks { top, count } => {
            let floor = store.retained_from().unwrap_or(u64::MAX);
            // The count's prefix, at most `count`'s, then each block, newest first, while the
            // reply fits and the archive's floor is not passed.
            let mut size = usize::from(count).encode_size();
            let mut blocks = Blocks(Vec::new());
            let lowest = top
                .saturating_sub(u64::from(count).saturating_sub(1))
                .max(floor);
            for height in (lowest..=top).rev() {
                let Some(block) = store.retained(height).await.map_err(read_error)? else {
                    return Err(Stop::Corrupt(format!(
                        "the retained-block archive lost block {height}, inside its floor {floor} and the tip"
                    )));
                };
                size += block_size(&block);
                if size > VALUE_MAX {
                    break;
                }
                blocks.0.push(block);
            }
            if blocks.0.is_empty() {
                return Ok(None);
            }
            blocks.encode()
        }
    };
    // Every reply is bounded by construction (`largest_sync_reply_fits_the_channel`); one that
    // is not is never sent.
    Ok((value.len() <= VALUE_MAX).then_some(value))
}
