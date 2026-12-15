//! The simulated network: Commonware's `p2p::simulated`, with the spec's "home" link profile
//! (consensus spec "Test plan").

use std::time::Duration;

use commonware_consensus::simplex::max_payload_size;
use commonware_cryptography::sha256::Digest as Sha256Digest;
use commonware_p2p::max_message_size;
use commonware_p2p::simulated::{self, Link, Network, Oracle};
use commonware_runtime::{Quota, Supervisor as _, deterministic};
use commonware_utils::{NZU32, NZUsize, Probability};
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;
use rand::{RngExt as _, SeedableRng, rngs::StdRng};

/// Simplex's three channels.
pub const VOTE: u64 = 0;
pub const CERTIFICATE: u64 = 1;
pub const RESOLVER: u64 = 2;
/// The coded runs' marshal channels (PR 5c): block backfill and shards.
pub const BACKFILL: u64 = 3;
pub const SHARDS: u64 = 4;

/// Per-peer message quota on each channel; far above what Simplex sends.
pub const QUOTA: Quota = Quota::per_second(NZU32!(1_024));

pub type Sender = simulated::Sender<ValidatorKey, deterministic::Context>;
pub type Receiver = simulated::Receiver<ValidatorKey>;
pub type Channel = (Sender, Receiver);

/// One node's three registered channels.
pub struct Channels {
    pub vote: Channel,
    pub certificate: Channel,
    pub resolver: Channel,
}

/// Starts the network for the committee `peers` plus `outsiders` (non-members, such as T14's
/// injectors), sized for a committee of `peers.len()` under Kestrel's scheme.
pub async fn start(
    context: &deterministic::Context,
    peers: &[ValidatorKey],
    outsiders: &[ValidatorKey],
) -> Oracle<ValidatorKey, deterministic::Context> {
    let n = u32::try_from(peers.len()).expect("small committee");
    let max_size = max_message_size([max_payload_size::<Scheme, Sha256Digest>(n)]);
    start_sized(context, peers, outsiders, max_size).await
}

/// As `start`, admitting messages of up to `max_size` bytes.
pub async fn start_sized(
    context: &deterministic::Context,
    peers: &[ValidatorKey],
    outsiders: &[ValidatorKey],
    max_size: u32,
) -> Oracle<ValidatorKey, deterministic::Context> {
    let (network, oracle) = Network::new_with_split_peers(
        context.child("network"),
        simulated::Config {
            max_size,
            max_peers_per_set: NZUsize!(peers.len() + outsiders.len()),
            disconnect_on_block: true,
            tracked_peer_sets: NZUsize!(1),
        },
        peers.iter().cloned(),
        outsiders.iter().cloned(),
    )
    .await;
    network.start();
    oracle
}

/// Registers `key`'s three channels.
pub async fn register(
    oracle: &Oracle<ValidatorKey, deterministic::Context>,
    key: &ValidatorKey,
) -> Channels {
    let control = oracle.control(key.clone());
    let channel = async |id| control.register(id, QUOTA).await.expect("register");
    Channels {
        vote: channel(VOTE).await,
        certificate: channel(CERTIFICATE).await,
        resolver: channel(RESOLVER).await,
    }
}

/// The spec's link profile "home": members alternate between North America (even index) and
/// Europe (odd); one-way latency 20–40 ms within a region and 45–60 ms across, fixed per
/// directed link from `seed`; jitter (standard deviation) 10 ms; 50 Mbps up and 300 Mbps down.
pub struct Home {
    pub seed: u64,
    /// Extra jitter (standard deviation) added to each directed link, in ms: drawn per link
    /// from this inclusive range, from `seed` (T8: 100–200 ms). (0, 0) adds none.
    pub extra_jitter_ms: (u64, u64),
    /// Messages delivered per thousand sent.
    pub delivered_per_mille: u64,
    /// Copies lost per thousand and sent again after the link's retransmission timeout, as TCP
    /// would (`coded/retransmit.rs`; coded runs only).
    pub retransmit_per_mille: u64,
    /// Every link 1–3 ms one way with 1 ms of jitter, in place of the regions: views far
    /// shorter than BP1's 50 ms, so blocks land 50 ms apart (`m1_catch_up` only).
    pub lan: bool,
}

impl Home {
    pub const UP_BYTES_PER_SEC: usize = 50_000_000 / 8;
    pub const DOWN_BYTES_PER_SEC: usize = 300_000_000 / 8;

    pub fn healthy(seed: u64) -> Self {
        Self {
            seed,
            extra_jitter_ms: (0, 0),
            delivered_per_mille: 1000,
            retransmit_per_mille: 0,
            lan: false,
        }
    }

    /// Healthy links within one building: blocks 50 ms apart (BP1), for `m1_catch_up`'s
    /// 12,000 heights within V2's 10 minutes.
    pub fn lan(seed: u64) -> Self {
        Self {
            lan: true,
            ..Self::healthy(seed)
        }
    }

    /// T8's faulty links: the home profile with 5% of messages dropped and 100–200 ms of extra
    /// jitter per link.
    pub fn lossy(seed: u64) -> Self {
        Self {
            seed,
            extra_jitter_ms: (100, 200),
            delivered_per_mille: 950,
            retransmit_per_mille: 0,
            lan: false,
        }
    }

    /// T8's faulty links as TCP sees them: the same jitter, and the same 5% of messages lost,
    /// but each lost copy sent again after the link's retransmission timeout, not dropped.
    pub fn tcp_like(seed: u64) -> Self {
        Self {
            delivered_per_mille: 1000,
            retransmit_per_mille: 50,
            ..Self::lossy(seed)
        }
    }

    /// T8's loss alone, to see which of its two faults costs what.
    pub fn loss_only(seed: u64) -> Self {
        Self {
            extra_jitter_ms: (0, 0),
            ..Self::lossy(seed)
        }
    }

    /// T8's jitter alone.
    pub fn jitter_only(seed: u64) -> Self {
        Self {
            delivered_per_mille: 1000,
            ..Self::lossy(seed)
        }
    }

    /// The link from member `from` to member `to`.
    pub fn link(&self, from: usize, to: usize) -> Link {
        let mut rng = StdRng::seed_from_u64(self.seed ^ ((from as u64) << 32 | to as u64));
        let same_region = from % 2 == to % 2;
        if self.lan {
            return Link {
                latency: Duration::from_millis(rng.random_range(1..=3)),
                jitter: Duration::from_millis(1),
                success_rate: Probability::new(self.delivered_per_mille, 1000).expect("per mille"),
            };
        }
        let ms = if same_region {
            rng.random_range(20..=40)
        } else {
            rng.random_range(45..=60)
        };
        let (lo, hi) = self.extra_jitter_ms;
        let extra = if hi > 0 { rng.random_range(lo..=hi) } else { 0 };
        Link {
            latency: Duration::from_millis(ms),
            jitter: Duration::from_millis(10 + extra),
            success_rate: Probability::new(self.delivered_per_mille, 1000).expect("per mille"),
        }
    }

    /// Links every ordered pair of `keys` and caps each member's bandwidth.
    pub async fn apply(
        &self,
        oracle: &Oracle<ValidatorKey, deterministic::Context>,
        keys: &[ValidatorKey],
    ) {
        for (i, a) in keys.iter().enumerate() {
            oracle
                .limit_bandwidth(
                    a.clone(),
                    Some(Self::UP_BYTES_PER_SEC),
                    Some(Self::DOWN_BYTES_PER_SEC),
                )
                .await
                .expect("bandwidth");
            for (j, b) in keys.iter().enumerate() {
                if i != j {
                    oracle
                        .add_link(a.clone(), b.clone(), self.link(i, j))
                        .await
                        .expect("link");
                }
            }
        }
    }

    /// Partitions `group` from the rest: removes every link between a member of `group` and a
    /// member outside it, both ways. Links within each side stay.
    pub async fn cut(
        &self,
        oracle: &Oracle<ValidatorKey, deterministic::Context>,
        keys: &[ValidatorKey],
        group: &[usize],
    ) {
        for (i, j) in across(keys.len(), group) {
            // A link already removed is not an error here.
            let _ = oracle.remove_link(keys[i].clone(), keys[j].clone()).await;
        }
    }

    /// Restores the links `cut` removed, with this profile's latency.
    pub async fn heal(
        &self,
        oracle: &Oracle<ValidatorKey, deterministic::Context>,
        keys: &[ValidatorKey],
        group: &[usize],
    ) {
        for (i, j) in across(keys.len(), group) {
            oracle
                .add_link(keys[i].clone(), keys[j].clone(), self.link(i, j))
                .await
                .expect("link");
        }
    }
}

/// Every ordered pair (i, j) with exactly one of i and j in `group`.
fn across(n: usize, group: &[usize]) -> Vec<(usize, usize)> {
    (0..n)
        .flat_map(|i| (0..n).map(move |j| (i, j)))
        .filter(|&(i, j)| group.contains(&i) != group.contains(&j))
        .collect()
}
