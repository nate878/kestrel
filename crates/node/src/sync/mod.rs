//! State sync over the network (storage Y1–Y6, network C3; decision 0053): one Commonware p2p
//! resolver on the sync channel, the one marshal runs on backfill. It starts before the store
//! exists and runs for the life of the node:
//! - [`serve::Serving`] is its producer, which serves nothing until the engine publishes the
//!   store and marshal's finalizations;
//! - [`fetch::Fetch`] makes the node's own requests through it (PR 8b's syncing start).

pub mod begin;
pub mod fetch;
pub mod key;
#[cfg(test)]
mod key_tests;
pub mod progress;
pub mod serve;
#[cfg(test)]
mod serve_tests;
pub mod source;

use crate::channels::{Framed, SYNC_MAX};
use commonware_p2p::{Blocker, Provider, Receiver, Sender};
use commonware_parallel::Strategy;
use commonware_resolver::p2p;
use commonware_runtime::{Clock, Handle, Metrics, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::{NZDuration, NZUsize};
use core::time::Duration;
use fetch::{Fetch, Routes};
use kestrel_consensus::key::ValidatorKey;
use kestrel_execution::state::REQUEST_TIMEOUT;
use rand_core::CryptoRng;
use serve::Serving;

/// The wait before a failed key is asked again, as marshal's backfill waits (`Timeouts::HOME`).
pub const FETCH_RETRY: Duration = Duration::from_millis(250);

/// The running sync service: its producer, its requests and the resolver's task.
pub struct Sync<E, T, S>
where
    E: commonware_storage::Context + Spawner + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    pub serving: Serving<E, T, S>,
    pub fetch: Fetch,
    pub handle: Handle<()>,
}

/// Starts the sync channel's resolver for member `me` on `channel`, under C1's frame limit,
/// choosing among the consensus network's `peers` and blocking through its `blocker`. Each
/// request times out after the Limits' [`REQUEST_TIMEOUT`].
pub fn start<E, T, St, S, R, P, B>(
    context: E,
    me: ValidatorKey,
    channel: (S, R),
    peers: P,
    blocker: B,
) -> Sync<E, T, St>
where
    E: commonware_storage::Context + Spawner + Supervisor + Clock + Metrics + CryptoRng,
    T: OrderedTranslator,
    St: Strategy,
    S: Sender<PublicKey = ValidatorKey>,
    R: Receiver<PublicKey = ValidatorKey>,
    P: Provider<PublicKey = ValidatorKey>,
    B: Blocker<PublicKey = ValidatorKey>,
{
    let serving = Serving::new(context.child("serve"));
    let routes = Routes::default();
    let (engine, mailbox) = p2p::Engine::new(
        context.child("resolver"),
        p2p::Config {
            peer_provider: peers,
            blocker,
            consumer: routes.clone(),
            producer: serving.clone(),
            mailbox_size: NZUsize!(1024),
            me: Some(me),
            fetch_timeout: NZDuration!(REQUEST_TIMEOUT),
            fetch_retry_delay: FETCH_RETRY,
            priority_requests: false,
            priority_responses: false,
        },
    );
    let (sender, receiver) = channel;
    let resolver = engine.start((sender, Framed::new(receiver, SYNC_MAX)));
    let fetch = Fetch::new(mailbox, &routes);
    // The returned handle owns the resolver: when the resolver stops, every waiting request
    // ends rather than waiting forever; when the handle is aborted, so is the resolver, even
    // before its task first runs (the task owns `Owned` from its creation).
    let mut owned = Owned {
        resolver: Some(resolver),
        routes,
    };
    let handle = context.child("watch").spawn(move |_| async move {
        if let Some(resolver) = owned.resolver.as_mut() {
            let _ = resolver.await;
        }
        // Dropped here: the routes close (aborting a finished resolver is a no-op).
        drop(owned);
    });
    Sync {
        serving,
        fetch,
        handle,
    }
}

/// The resolver's task and the routes it feeds. Dropped, as when the handle that owns it is
/// aborted, it aborts the resolver; either way every waiting request ends.
struct Owned {
    resolver: Option<Handle<()>>,
    routes: Routes,
}

impl Drop for Owned {
    fn drop(&mut self) {
        if let Some(resolver) = self.resolver.take() {
            resolver.abort();
        }
        self.routes.close();
    }
}
