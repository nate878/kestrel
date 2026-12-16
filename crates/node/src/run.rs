//! `kestrel node start`'s one path (network D2; decision 0054): the stores and their chain
//! check, then signer K1 (both inside `start::start`), then the networks, then the engine. The
//! handshake signs with the consensus key (handshake I2), so no network starts before K1 has
//! authorized it. There is no syncing start: a node whose stores are lost stops.

use std::sync::Arc;
use std::time::Duration;

use commonware_parallel::Sequential;
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _, tokio};
use commonware_storage::translator::EightCap;
use commonware_utils::sync::AsyncMutex;
use futures::FutureExt as _;
use futures::future::{self, Either};
use kestrel_consensus::handshake::{HandshakeSigner, set_process_chain};
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::state::Layout;

use crate::channels::Limits;
use crate::clients::Clients;
use crate::config::Node;
use crate::engine::{self, Network, Timeouts};
use crate::pool::Admission;
use crate::start::{self, Begin, Stop};

/// The store's layout in a node's storage directory.
pub fn layout() -> Layout<EightCap, Sequential> {
    Layout {
        prefix: "store".into(),
        translator: EightCap,
        strategy: Sequential,
    }
}

/// How often `report` hears the committed height.
const REPORT_EVERY: Duration = Duration::from_secs(10);

/// Runs node `node` until it must stop, and returns why. `report` is called with the committed
/// height every 10 s while it runs.
pub async fn run(
    context: tokio::Context,
    node: Node,
    report: impl Fn(u64) + Send + 'static,
) -> Stop {
    // 1–2. The stores and their chain check, then K1 (network D2).
    let started = start::start(
        context.child("node"),
        start::Config {
            layout: layout(),
            genesis: node.genesis.clone(),
            votes: true,
            charge: None,
            begin: Begin::Genesis,
        },
    )
    .await;
    let mut running = match started {
        Ok(running) => running,
        Err(stop) => return stop,
    };
    let Some(signing) = running.key.take() else {
        return Stop::Genesis("a devnet node votes, but K1 returned no key".into());
    };
    // 3. The networks, under the key K1 authorized.
    if let Err(e) = set_process_chain(node.chain) {
        return Stop::Genesis(format!("the process chain: {e:?}"));
    }
    let handshake =
        CompositeSigningKey::from_bytes(&signing.to_bytes(), CompositePurpose::ValidatorConsensus)
            .map_err(|e| format!("{e:?}"))
            .and_then(|k| HandshakeSigner::new(k).map_err(|e| format!("{e:?}")));
    let handshake = match handshake {
        Ok(h) => h,
        Err(e) => return Stop::Genesis(format!("the handshake key: {e}")),
    };
    let limits = Limits::compute(&node.key);
    let nets = match crate::net::start(
        &context,
        handshake,
        &node.chain,
        &limits,
        &node.consensus,
        &node.ingress,
    ) {
        Ok(nets) => nets,
        Err(e) => return Stop::Genesis(format!("the networks: {e}")),
    };
    // 4. The engine, serving sync from the store it publishes.
    let sync = crate::sync::start(
        context.child("sync"),
        node.key.clone(),
        nets.sync,
        nets.consensus.clone(),
        nets.consensus.clone(),
    );
    let params = match Chain::of(&node.genesis) {
        Ok(chain) => *chain.params(),
        Err(e) => return Stop::Genesis(format!("{e:?}")),
    };
    let admission = Arc::new(AsyncMutex::new(Admission::new(
        context.child("admission"),
        params,
    )));
    let handle = engine::engine(
        context.child("engine"),
        &running,
        signing,
        engine::Config {
            genesis: node.genesis.clone(),
            admission,
            timeouts: Timeouts::HOME,
            tap: None,
        },
        Network {
            votes: nets.votes,
            certificates: nets.certificates,
            resolver: nets.resolver,
            backfill: nets.backfill,
            shards: nets.shards,
            peers: nets.consensus.clone(),
            blocker: nets.consensus,
        },
        Clients {
            transactions: nets.transactions,
            proofs: nets.proofs,
        },
        sync.serving.clone(),
    )
    .await;
    let handle = match handle {
        Ok(handle) => handle,
        Err(stop) => return stop,
    };
    let published = running.store.published();
    let reporter = context.child("report").spawn(move |context| async move {
        loop {
            context.sleep(REPORT_EVERY).await;
            report(published.tip().header.height);
        }
    });
    let stop = match future::select(handle, running.stopped().boxed()).await {
        Either::Left((Ok(stop), _)) | Either::Right((stop, _)) => stop,
        Either::Left((Err(e), _)) => Stop::Corrupt(format!("the engine ended: {e}")),
    };
    reporter.abort();
    stop
}

#[cfg(test)]
#[path = "run_tests.rs"]
mod tests;
