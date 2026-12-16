//! The hidden `kestrel devnet flood <dir> <client>` (network C2, D3): a misbehaving client for
//! `devnet_smoke`. Under client `client`'s key it sends every node, on both ingress channels,
//! frames of the ingress network's `MAX_MESSAGE` that decode as nothing, as fast as its links
//! take them, until stopped. The nodes must keep committing, with their channel queues within
//! C2's bound.

use std::path::Path;
use std::time::Duration;

use commonware_p2p::{Recipients, Sender as _};
use commonware_runtime::{Clock as _, tokio};
use kestrel_consensus::handshake::{HandshakeSigner, set_process_chain};
use kestrel_consensus::key::ValidatorKey;
use kestrel_execution::ledger::validity::Chain;
use kestrel_node::channels::{INGRESS, Limits};
use kestrel_node::config::{Devnet, loopback};
use kestrel_node::net;

/// How often the frames sent are printed.
const REPORT: Duration = Duration::from_secs(10);

/// Floods the devnet in `dir` from client `client` until stopped.
pub fn run(dir: &Path, client: usize) -> Result<(), String> {
    let devnet = Devnet::load(dir)?;
    let genesis = std::fs::read(dir.join(&devnet.genesis))
        .map_err(|e| format!("cannot read the genesis: {e}"))?;
    let chain = Chain::of(&genesis).map_err(|e| format!("the genesis: {e:?}"))?;
    let chain_id = chain.params().chain_id;
    set_process_chain(chain_id).map_err(|e| format!("the process chain: {e:?}"))?;
    let key = crate::devnet::client_key(dir, client)?;
    let me: ValidatorKey = key.public_key().into();
    if devnet.clients.get(client) != Some(&me) {
        return Err(format!(
            "client {client}'s key file does not match devnet.json"
        ));
    }
    let signer = HandshakeSigner::new(key).map_err(|e| format!("the client key: {e:?}"))?;
    let nodes: Vec<_> = devnet
        .nodes
        .iter()
        .map(|n| (n.key.clone(), loopback(n.ingress)))
        .collect();
    commonware_runtime::Runner::start(
        tokio::Runner::new(tokio::Config::new()),
        |context| async move {
            let limits = Limits::compute(&me);
            let net = net::client(&context, signer, &chain_id, &limits, &nodes)?;
            let frame = vec![0xff; limits.max_message_of(&INGRESS)];
            let (mut transactions, mut proofs) = (net.transactions.0, net.proofs.0);
            let (mut sent, mut since) = (0usize, context.current());
            loop {
                for channel in [&mut transactions, &mut proofs] {
                    sent += channel.send(Recipients::All, frame.clone(), false).len();
                }
                if context.current().duration_since(since).unwrap_or_default() >= REPORT {
                    crate::output::out(&format!("flood: {sent} frames sent"));
                    (sent, since) = (0, context.current());
                }
                context.sleep(Duration::from_micros(100)).await;
            }
        },
    )
}
