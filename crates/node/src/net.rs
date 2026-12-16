//! The devnet's two real networks (network PS1, PS2, D4; handshake B1–B2; decision 0054, D-2):
//! Commonware's `lookup` with `Cups<Sake<HandshakeSigner>, ChaCha20Poly1305>` at SAKE V1 and
//! CUPS V1, classical X25519, loopback only. The consensus network tracks the committee; the
//! ingress network tracks the committee and, as secondaries (accepted, never dialed), the
//! devnet's clients (decision 0052).

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::time::Duration;

use commonware_cryptography::chacha20_poly1305::ChaCha20Poly1305;
use commonware_p2p::authenticated::lookup;
use commonware_p2p::{Address, AddressableManager as _, AddressableTrackedPeers};
use commonware_runtime::{Clock, Metrics, Network as RNetwork, Resolver, Spawner, Supervisor};
use commonware_stream::cups::{self, Cups};
use commonware_stream::sake::{self, Sake};
use commonware_utils::ordered::Map;
use kestrel_consensus::handshake::{HandshakeSigner, interim_namespace};
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::context::ChainId;
use rand_core::CryptoRng;

use crate::channels::{
    BACKFILL, CERTIFICATES, CLIENT_PEERS, CONSENSUS_PEERS, INGRESS, Limits, PROOFS, RESOLVER,
    SHARDS, SYNC, TRANSACTIONS, VOTES, quota,
};

/// The transport B1 names.
pub type Upgrader = Cups<Sake<HandshakeSigner>, ChaCha20Poly1305>;
/// A registered channel's two ends on a devnet network.
pub type Channel<E> = (
    lookup::Sender<ValidatorKey, E>,
    lookup::Receiver<ValidatorKey>,
);
/// A network's peer manager and blocker.
pub type Oracle = lookup::Oracle<ValidatorKey>;

/// Where one network listens and whom it tracks.
pub struct Peers {
    /// This node's listening address (loopback).
    pub listen: SocketAddr,
    /// Peers it dials and accepts: the committee, with their addresses on this network.
    pub primary: Vec<(ValidatorKey, SocketAddr)>,
    /// Peers it only accepts: the devnet's clients, on the ingress network.
    pub secondary: Vec<ValidatorKey>,
}

/// Both networks, started, with their channels.
pub struct Networks<E: Spawner + Clock + Metrics> {
    pub votes: Channel<E>,
    pub certificates: Channel<E>,
    pub resolver: Channel<E>,
    pub backfill: Channel<E>,
    pub shards: Channel<E>,
    pub sync: Channel<E>,
    pub consensus: Oracle,
    pub transactions: Channel<E>,
    pub proofs: Channel<E>,
    pub ingress: Oracle,
    pub handles: [commonware_runtime::Handle<()>; 2],
}

fn upgrader(signer: HandshakeSigner) -> Upgrader {
    Cups::new(
        Sake {
            signer,
            synchrony_bound: Duration::from_secs(5),
            max_handshake_age: Duration::from_secs(10),
            version: sake::Version::V1,
        },
        cups::Version::V1,
    )
}

/// One `lookup` network on loopback under B2's namespace, tracking `peers` as set 0.
pub(crate) fn network<E>(
    context: E,
    signer: HandshakeSigner,
    chain: &ChainId,
    peers: &Peers,
    max_peers: usize,
    max_message: usize,
) -> Result<(lookup::Network<E, Upgrader>, Oracle), String>
where
    E: Spawner + Clock + Metrics + Supervisor + RNetwork + Resolver + CryptoRng,
{
    if !peers.listen.ip().is_loopback() || peers.primary.iter().any(|(_, a)| !a.ip().is_loopback())
    {
        return Err("a devnet network listens and dials on loopback only (network D1)".into());
    }
    let max_message = u32::try_from(max_message).map_err(|e| format!("frame limit: {e}"))?;
    let max_peers = NonZeroUsize::new(max_peers).ok_or("no peers")?;
    let config = lookup::Config::local(
        upgrader(signer),
        &interim_namespace(chain),
        peers.listen,
        max_peers,
        max_message,
        NonZeroUsize::new(1_024).ok_or("mailbox")?,
    );
    let (network, mut oracle) = lookup::Network::new(context, config);
    let primary = peers
        .primary
        .iter()
        .map(|(k, a)| (k.clone(), Address::from(*a)))
        .collect::<Vec<_>>();
    // A client has no address of its own: secondaries are only accepted, never dialed.
    let unspecified = SocketAddr::from(([127, 0, 0, 1], 0));
    let secondary = peers
        .secondary
        .iter()
        .map(|k| (k.clone(), Address::from(unspecified)))
        .collect::<Vec<_>>();
    let tracked = AddressableTrackedPeers::new(
        Map::try_from(primary).map_err(|e| format!("primary peers: {e:?}"))?,
        Map::try_from(secondary).map_err(|e| format!("secondary peers: {e:?}"))?,
    );
    let _ = oracle.track(0, tracked);
    Ok((network, oracle))
}

/// Starts the consensus network (every consensus channel and sync) and the ingress network
/// (transactions and proofs), each under its own child of `context`.
pub fn start<E>(
    context: &E,
    signer: HandshakeSigner,
    chain: &ChainId,
    limits: &Limits,
    consensus: &Peers,
    ingress: &Peers,
) -> Result<Networks<E>, String>
where
    E: Spawner + Clock + Metrics + Supervisor + RNetwork + Resolver + CryptoRng,
{
    let (mut net, consensus_oracle) = network(
        context.child("consensus"),
        signer.clone(),
        chain,
        consensus,
        CONSENSUS_PEERS,
        limits.max_message(),
    )?;
    let mut register = |id| net.register(id, quota(id));
    let (votes, certificates, resolver, backfill, shards, sync) = (
        register(VOTES),
        register(CERTIFICATES),
        register(RESOLVER),
        register(BACKFILL),
        register(SHARDS),
        register(SYNC),
    );
    let (mut client_net, ingress_oracle) = network(
        context.child("ingress"),
        signer,
        chain,
        ingress,
        CONSENSUS_PEERS + CLIENT_PEERS,
        limits.max_message_of(&INGRESS),
    )?;
    let transactions = client_net.register(TRANSACTIONS, quota(TRANSACTIONS));
    let proofs = client_net.register(PROOFS, quota(PROOFS));
    Ok(Networks {
        votes,
        certificates,
        resolver,
        backfill,
        shards,
        sync,
        consensus: consensus_oracle,
        transactions,
        proofs,
        ingress: ingress_oracle,
        handles: [net.start(), client_net.start()],
    })
}

#[cfg(test)]
#[path = "net_tests.rs"]
mod tests;
