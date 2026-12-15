//! D-5: how a start begins. `Genesis` opens the provisioned stores; `Sync` is a member that lost
//! its store (and marshal's data) but kept its signer record: it takes a peer's offer as X,
//! verified through its finalization, and runs the handover over the resolver (storage Y1–Y5),
//! then opens through G4 as any start does. Every reply that fails a check is refused, which
//! blocks its peer, and the key is asked of another; a peer's fault is never corruption.
//! Tests: `engine_sync_tests.rs` (the offer check); the whole start runs in the sim, where a
//! chain is finalized (`m1_state_sync`).

use super::fetch::{Fetch, Reply};
use super::key::{Blocks, Key, Pins, Tip};
use super::progress::Progress;
use super::source::StateSource;
use crate::start::{Finalized, Stop};
use bytes::Bytes;
use commonware_codec::{Copying, Decode as _, DecodeExt as _};
use commonware_parallel::{Sequential, Strategy};
use commonware_runtime::{Clock, Metrics, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use core::pin::pin;
use core::time::Duration;
use futures::future::{Either, select};
use kestrel_consensus::committee::MAX_ADMITTED;
use kestrel_consensus::finalization::finalized_block;
use kestrel_consensus::scheme::CommitteeVerifier;
use kestrel_crypto::context::ChainId;
use kestrel_execution::state::{self, Layout, Offer, Peer, Reject, SyncError};
use kestrel_execution::store::{
    self, BACKFILL_BATCH, Backfilled, Finished, Handover, Kept, Store, retention,
};
use kestrel_protocol::genesis::Genesis;
use kestrel_protocol::header::Header;
use rand_core::CryptoRng;
use std::sync::Arc;

/// D-10: a syncing start that has not finished within this long stops with `Stop::Sync`; the
/// operator restarts it, and the sync resumes from what is already stored (Y1.5, Y5). CW's
/// resolver retries without limit (`p2p/fetcher.rs:530-535`), so this is the sync's one bound.
pub const SYNC_LIMIT: Duration = Duration::from_secs(30 * 60);

/// How the node's stores come to be opened (decision 0053, D-5).
pub enum Begin {
    /// The provisioned stores, from genesis or a restart.
    Genesis,
    /// A peer's state, through this node's sync resolver. A restart after the handover finished
    /// opens the stores as `Genesis` does.
    Sync(Fetch),
}

/// The checked parts of an offer reply: X's header, the offer at it, and X's finalization.
pub struct Checked {
    pub x: Header,
    pub offer: Offer,
    pub finalization: Vec<u8>,
}

/// D-5: a reply to `Key::Offer` is taken only if it decodes, its finalization verifies under
/// `verifier` (the genesis committee), and that finalization names the header. `None` refuses
/// it.
pub fn checked_tip(
    value: Bytes,
    verifier: &CommitteeVerifier,
    rng: &mut impl CryptoRng,
) -> Option<Checked> {
    let tip = Tip::decode(value).ok()?;
    let x = Header::decode(&tip.header).ok()?;
    let finalized = Finalized::decode_cfg(Copying(&tip.finalization[..]), &MAX_ADMITTED).ok()?;
    if !finalized.verify(rng, verifier, &Sequential) {
        return None;
    }
    (finalized_block(&tip.finalization)? == x.digest).then_some(Checked {
        x,
        offer: tip.offer,
        finalization: tip.finalization,
    })
}

/// D-5's syncing start: the stores at a peer's X, opened through G4. Stores that already open
/// (a restart after the handover) are returned as they are.
pub async fn join<E, T, S>(
    context: E,
    layout: &Layout<T, S>,
    chain_id: &ChainId,
    genesis: &[u8],
    fetch: &Fetch,
) -> Result<Store<E, T, S>, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock + Metrics + CryptoRng,
    T: OrderedTranslator,
    S: Strategy,
{
    // The limit runs from entry. CW's sleep is monotonic: in the tokio runtime it is
    // `tokio::time::sleep` (`commonware-runtime tokio/runtime.rs:711-713`). No clock is read.
    let limit = pin!(context.sleep(SYNC_LIMIT));
    let joining = pin!(opened_or_synced(&context, layout, chain_id, genesis, fetch));
    match select(joining, limit).await {
        Either::Left((joined, _)) => joined,
        Either::Right(((), _)) => Err(Stop::Sync(format!(
            "the sync did not finish within {} minutes; restart the node to resume it",
            SYNC_LIMIT.as_secs() / 60
        ))),
    }
}

/// Stores that already open, or a sync into a directory no other handover left.
async fn opened_or_synced<E, T, S>(
    context: &E,
    layout: &Layout<T, S>,
    chain_id: &ChainId,
    genesis: &[u8],
    fetch: &Fetch,
) -> Result<Store<E, T, S>, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock + Metrics + CryptoRng,
    T: OrderedTranslator,
    S: Strategy,
{
    match Store::open(context.child("store"), layout).await {
        Err(store::Error::State(state::Error::ConfigIdMissing)) => {}
        opened => return opened.map_err(Stop::Store),
    }
    // Data that no handover of this binary left are refused before any peer is asked.
    Handover::<E, T, S>::may_begin(context, layout)
        .await
        .map_err(Stop::Store)?;
    let progress = Progress::new(&context.child("progress"));
    sync(context, layout, chain_id, genesis, fetch, &progress).await
}

/// The handover over the resolver, from the first verified offer.
async fn sync<E, T, S>(
    context: &E,
    layout: &Layout<T, S>,
    chain_id: &ChainId,
    genesis: &[u8],
    fetch: &Fetch,
    progress: &Progress,
) -> Result<Store<E, T, S>, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock + Metrics + CryptoRng,
    T: OrderedTranslator,
    S: Strategy,
{
    let genesis = Genesis::decode(genesis).map_err(|e| Stop::Genesis(format!("{e:?}")))?;
    let committee =
        kestrel_execution::genesis::admit(&genesis).map_err(|e| Stop::Genesis(format!("{e:?}")))?;
    let verifier = CommitteeVerifier::new(chain_id, committee.committee());
    let mut rng = context.child("rng");

    let mut offers = ask(fetch, Key::Offer)?;
    loop {
        let reply = next(&mut offers).await?;
        let Some(tip) = checked_tip(reply.value.clone(), &verifier, &mut rng) else {
            reply.refuse();
            continue;
        };
        // b keeps R3's window below X (Y2), or 0 near genesis.
        let b = retention(u64::MAX, tip.x.height, Kept::V2).b;
        let mut handover = Handover::begin(context.child("handover"), layout, tip.x, b, Kept::V2)
            .await
            .map_err(Stop::Store)?;
        let source = StateSource::new(context.child("state"), fetch.clone(), progress.clone());
        let peer = Peer {
            offer: tip.offer,
            source: Arc::new(source),
        };
        // The offer stays unjudged until the state it led to is synced.
        match handover.sync_state(peer).await {
            Ok(()) => {
                progress.offer(context.current(), reply.value.len() as u64);
                reply.accept();
            }
            // The resolver, not the offer, failed: the offer is left unjudged.
            Err(SyncError::Refused(Reject::Source(_))) => continue,
            Err(SyncError::Refused(_)) => {
                reply.refuse();
                continue;
            }
            Err(SyncError::State(e)) => return Err(Stop::Store(e.into())),
        }
        let handover = backfill(context, handover, fetch, b, progress).await?;
        return finish(context, handover, fetch, b, tip.finalization, progress).await;
    }
}

/// Y3 and Y5 step 2: blocks from X down to b, newest first, a batch per request.
async fn backfill<E, T, S>(
    context: &E,
    mut handover: Handover<E, T, S>,
    fetch: &Fetch,
    b: u64,
    progress: &Progress,
) -> Result<Handover<E, T, S>, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock,
    T: OrderedTranslator,
    S: Strategy,
{
    while let Some(top) = handover.next() {
        let count = (top - b + 1).min(BACKFILL_BATCH as u64);
        let count = u16::try_from(count).unwrap_or(u16::MAX);
        let mut asked = ask(fetch, Key::Blocks { top, count })?;
        loop {
            let reply = next(&mut asked).await?;
            let Ok(blocks) = Blocks::decode(reply.value.clone()) else {
                reply.refuse();
                continue;
            };
            let count = blocks.0.len() as u64;
            match handover.backfill(blocks.0).await.map_err(Stop::Store)? {
                Backfilled::Accepted(next) => {
                    handover = next;
                    let bytes = reply.value.len() as u64;
                    progress.blocks(context.current(), count, bytes);
                    reply.accept();
                    break;
                }
                Backfilled::Refused(next, _) => {
                    handover = next;
                    reply.refuse();
                }
            }
        }
    }
    Ok(handover)
}

/// Y5 steps 3–7 with a peer's pins at b; refused pins are asked of another peer.
async fn finish<E, T, S>(
    context: &E,
    mut handover: Handover<E, T, S>,
    fetch: &Fetch,
    b: u64,
    finalization: Vec<u8>,
    progress: &Progress,
) -> Result<Store<E, T, S>, Stop>
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock,
    T: OrderedTranslator,
    S: Strategy,
{
    let mut asked = ask(fetch, Key::Pins(b))?;
    loop {
        let reply = next(&mut asked).await?;
        let Ok(pins) = Pins::decode(reply.value.clone()) else {
            reply.refuse();
            continue;
        };
        match handover
            .finish(pins.0, finalization.clone())
            .await
            .map_err(Stop::Store)?
        {
            Finished::Open(store) => {
                progress.pins(context.current(), reply.value.len() as u64);
                reply.accept();
                return Ok(store);
            }
            Finished::Refused(back, _) => {
                handover = back;
                reply.refuse();
            }
        }
    }
}

fn ask(fetch: &Fetch, key: Key) -> Result<super::fetch::Request, Stop> {
    fetch
        .request(key)
        .ok_or_else(|| Stop::Sync("the sync resolver did not take a request".into()))
}

async fn next(asked: &mut super::fetch::Request) -> Result<Reply, Stop> {
    asked
        .next()
        .await
        .ok_or_else(|| Stop::Sync("the sync resolver stopped".into()))
}
