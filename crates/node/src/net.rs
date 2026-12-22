//! The devnet's two real networks (network PS1, PS2, D1, D4; handshake B1–B2; decision 0054):
//! Commonware's `lookup` with `Cups<Sake<HandshakeSigner>, ChaCha20Poly1305>` at SAKE V1 and
//! CUPS V1, classical X25519: on loopback, or (`Peers::public`, a devnet build only) on any
//! address with CW's IP check off. The consensus network tracks the committee; the
//! ingress network tracks the node itself and, as secondaries (accepted, never dialed), the
//! devnet's clients (decision 0052). Each retains one peer set (network C2).

use std::net::SocketAddr;
use std::num::NonZeroUsize;
use std::time::Duration;

use commonware_cryptography::Signer as _;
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
    BACKFILL, CERTIFICATES, CONSENSUS_PEERS, INGRESS, INGRESS_PEERS, Limits, PROOFS, RESOLVER,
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
    /// This node's listening address: loopback, or all interfaces on a public devnet.
    pub listen: SocketAddr,
    /// Peers it dials and accepts: the committee, with their addresses on this network (an IP
    /// address, or a name CW resolves at each dial).
    pub primary: Vec<(ValidatorKey, Address)>,
    /// Peers it only accepts: the devnet's clients, on the ingress network.
    pub secondary: Vec<ValidatorKey>,
    /// Beyond loopback (network D1; only a devnet build sets it, through `Devnet::load`): any
    /// address, and CW's IP check off, since behind NAT or DNS a peer's source address is
    /// unknown; every peer is still authenticated by its key and the peer set (PS1, I1–I3).
    pub public: bool,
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

/// How often a client's dialer dials its next node. CW's dialer dials one peer per tick, so at
/// `local`'s 500 ms a wallet linked its fourth node 1.5 s after starting, and its first
/// requests waited on unlinked nodes (PR 10b: about 1.6 s of a 2 s `send`). Clients only:
/// nodes keep CW's 500 ms (at 50 ms, nodes dialing each other at once churned their links and
/// the devnet slowed from about 20 blocks a second to 3). Each peer is still dialed at most once
/// per `peer_connection_cooldown` (1 s).
const CLIENT_DIAL_FREQUENCY: Duration = Duration::from_millis(50);

/// One `lookup` network's configuration: CW's local defaults, B2's namespace, and one retained
/// peer set of at most `max_peers` (the node itself counted, as CW counts it), so each channel's
/// mailbox holds its burst × `max_peers` frames, as network C2 computes.
pub(crate) fn config(
    signer: HandshakeSigner,
    chain: &ChainId,
    listen: SocketAddr,
    max_peers: usize,
    max_message: usize,
) -> Result<lookup::Config<Upgrader>, String> {
    let max_message = u32::try_from(max_message).map_err(|e| format!("frame limit: {e}"))?;
    let max_peers = NonZeroUsize::new(max_peers).ok_or("no peers")?;
    let mut config = lookup::Config::local(
        upgrader(signer),
        &interim_namespace(chain),
        listen,
        max_peers,
        max_message,
        NonZeroUsize::new(1_024).ok_or("mailbox")?,
    );
    config.tracked_peer_sets = NonZeroUsize::MIN;
    Ok(config)
}

/// How many networks this process has built, for the test that K1 comes first (network D2).
#[cfg(test)]
static BUILT: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);

#[cfg(test)]
pub(crate) fn built() -> usize {
    BUILT.load(std::sync::atomic::Ordering::SeqCst)
}

/// One `lookup` network, tracking `peers` as its only set: on loopback unless `peers.public`.
pub(crate) fn network<E>(
    context: E,
    signer: HandshakeSigner,
    chain: &ChainId,
    peers: &Peers,
    max_peers: usize,
    max_message: usize,
    dial_frequency: Option<Duration>,
) -> Result<(lookup::Network<E, Upgrader>, Oracle), String>
where
    E: Spawner + Clock + Metrics + Supervisor + RNetwork + Resolver + CryptoRng,
{
    #[cfg(test)]
    BUILT.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
    if !peers.public
        && (!peers.listen.ip().is_loopback()
            || peers
                .primary
                .iter()
                .any(|(_, a)| !matches!(a, Address::Symmetric(s) if s.ip().is_loopback())))
    {
        return Err("a devnet network listens and dials on loopback only (network D1)".into());
    }
    let mut distinct: Vec<&ValidatorKey> = peers.primary.iter().map(|(k, _)| k).collect();
    distinct.extend(peers.secondary.iter());
    let me = signer.public_key();
    distinct.push(&me);
    distinct.sort();
    distinct.dedup();
    if distinct.len() > max_peers {
        return Err(format!(
            "{} peers, more than this network's {max_peers}",
            distinct.len()
        ));
    }
    // CW's listener panics on a failed bind: a port already in use is refused here instead.
    // (Another process may still take it before CW binds; then CW's panic stops the node.)
    std::net::TcpListener::bind(peers.listen)
        .map_err(|e| format!("cannot listen on {}: {e} (in use?)", peers.listen))?;
    let mut config = config(signer, chain, peers.listen, max_peers, max_message)?;
    if let Some(every) = dial_frequency {
        config.dial_frequency = every;
    }
    config.bypass_ip_check = peers.public;
    let (network, mut oracle) = lookup::Network::new(context, config);
    let primary = peers.primary.clone();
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
        None,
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
        INGRESS_PEERS,
        limits.max_message_of(&INGRESS),
        None,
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

/// A devnet client's ingress network (decision 0052): it dials every node's ingress listener
/// under its client key and carries only the transaction and proof channels. Its own listener
/// is on an ephemeral loopback port; nodes never dial a client.
pub struct ClientNetwork<E: Spawner + Clock + Metrics> {
    pub transactions: Channel<E>,
    pub proofs: Channel<E>,
    pub oracle: Oracle,
    pub handle: commonware_runtime::Handle<()>,
}

/// Starts a client's ingress network to `nodes` (each node's key and ingress address); with
/// `public` (a devnet build), nodes may be beyond loopback.
pub fn client<E>(
    context: &E,
    signer: HandshakeSigner,
    chain: &ChainId,
    limits: &Limits,
    nodes: &[(ValidatorKey, Address)],
    public: bool,
) -> Result<ClientNetwork<E>, String>
where
    E: Spawner + Clock + Metrics + Supervisor + RNetwork + Resolver + CryptoRng,
{
    let listen = SocketAddr::from(([127, 0, 0, 1], 0));
    let mut primary = nodes.to_vec();
    primary.push((signer.public_key(), Address::Symmetric(listen)));
    let peers = Peers {
        listen,
        primary,
        secondary: Vec::new(),
        public,
    };
    let (mut net, oracle) = network(
        context.child("client"),
        signer,
        chain,
        &peers,
        CONSENSUS_PEERS + 1,
        limits.max_message_of(&INGRESS),
        Some(CLIENT_DIAL_FREQUENCY),
    )?;
    let transactions = net.register(TRANSACTIONS, quota(TRANSACTIONS));
    let proofs = net.register(PROOFS, quota(PROOFS));
    Ok(ClientNetwork {
        transactions,
        proofs,
        oracle,
        handle: net.start(),
    })
}

#[cfg(test)]
#[path = "net_tests.rs"]
mod tests;
