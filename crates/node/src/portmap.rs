//! Port mapping on a public devnet (network D5; owner, 2026-12-16): the gateway is asked to map
//! a node's ports (TCP) to the same external ports, by PCP, then NAT-PMP (`crab_nat`), then
//! UPnP-IGD (`igd-next`). One request is in flight at a time, each waits at most
//! [`REQUEST`], replies are read into fixed buffers (`crab_nat`) or capped at 1 MiB
//! (`igd-next`), and a whole attempt takes at most [`ATTEMPT`]. A mapping to other external
//! ports, or of some ports only, is removed and fails. Nothing here stops a node.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::num::NonZeroU16;
use std::time::Duration;

use crab_nat::{InternetProtocol, PortMapping, PortMappingOptions, PortMappingType, TimeoutConfig};

/// The longest one request to the gateway waits.
pub const REQUEST: Duration = Duration::from_secs(2);
/// The longest one attempt takes: discovery, fallback and cleanup included.
pub const ATTEMPT: Duration = Duration::from_secs(15);
/// The lease asked for; each is renewed at half what the gateway granted.
pub const LEASE: Duration = Duration::from_secs(2 * 60 * 60);

/// How a port was mapped.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Protocol {
    Pcp,
    NatPmp,
    Upnp,
}

impl std::fmt::Display for Protocol {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Self::Pcp => "PCP",
            Self::NatPmp => "NAT-PMP",
            Self::Upnp => "UPnP",
        })
    }
}

enum Inner {
    Crab(PortMapping),
    Upnp(igd_next::aio::Gateway<igd_next::aio::tokio::Tokio>),
}

/// One mapped port.
pub struct Lease {
    pub protocol: Protocol,
    pub port: u16,
    /// The gateway's public address and the (same) external port.
    pub external: SocketAddrV4,
    /// What the gateway granted.
    pub lifetime: Duration,
    inner: Inner,
}

fn timeouts() -> TimeoutConfig {
    TimeoutConfig {
        initial_timeout: Duration::from_millis(250),
        max_retries: 2,
        max_retry_timeout: Some(REQUEST),
    }
}

fn nz(port: u16) -> Result<NonZeroU16, String> {
    NonZeroU16::new(port).ok_or_else(|| "port 0".to_string())
}

/// Maps every one of `ports` from `local` through `gateway`, or none: the first protocol that
/// maps them all, to the same external ports, within [`ATTEMPT`].
pub async fn map(gateway: Ipv4Addr, local: Ipv4Addr, ports: &[u16]) -> Result<Vec<Lease>, String> {
    match tokio::time::timeout(ATTEMPT, map_inner(gateway, local, ports)).await {
        Ok(result) => result,
        Err(_) => Err(format!(
            "the gateway did not finish within {} s",
            ATTEMPT.as_secs()
        )),
    }
}

async fn map_inner(
    gateway: Ipv4Addr,
    local: Ipv4Addr,
    ports: &[u16],
) -> Result<Vec<Lease>, String> {
    let crab = match crab(gateway, local, ports).await {
        Ok(leases) => return Ok(leases),
        Err(why) => why,
    };
    upnp(local, ports)
        .await
        .map_err(|upnp| format!("PCP and NAT-PMP: {crab}; UPnP: {upnp}"))
}

async fn crab(gateway: Ipv4Addr, local: Ipv4Addr, ports: &[u16]) -> Result<Vec<Lease>, String> {
    let mut leases = Vec::new();
    for &port in ports {
        let options = PortMappingOptions {
            external_port: Some(nz(port)?),
            lifetime_seconds: u32::try_from(LEASE.as_secs()).ok(),
            timeout_config: Some(timeouts()),
        };
        let mapped = PortMapping::new(
            gateway.into(),
            IpAddr::V4(local),
            InternetProtocol::Tcp,
            nz(port)?,
            options,
        )
        .await;
        let mapping = match mapped {
            Ok(m) => m,
            Err(e) => {
                remove(leases).await;
                return Err(format!("{e:?}"));
            }
        };
        let (protocol, external) = match mapping.mapping_type() {
            PortMappingType::Pcp { external_ip, .. } => (Protocol::Pcp, external_ip),
            PortMappingType::NatPmp => (
                Protocol::NatPmp,
                IpAddr::V4(
                    crab_nat::natpmp::external_address(gateway.into(), Some(timeouts()))
                        .await
                        .map_err(|e| format!("{e:?}"))?,
                ),
            ),
        };
        let lease = Lease {
            protocol,
            port,
            external: SocketAddrV4::new(v4(external)?, mapping.external_port().get()),
            lifetime: Duration::from_secs(u64::from(mapping.lifetime())),
            inner: Inner::Crab(mapping),
        };
        leases.push(lease);
        if leases.last().is_some_and(|l| l.external.port() != port) {
            remove(leases).await;
            return Err(format!(
                "the gateway offered another external port for {port}"
            ));
        }
    }
    Ok(leases)
}

fn v4(ip: IpAddr) -> Result<Ipv4Addr, String> {
    match ip {
        IpAddr::V4(v4) => Ok(v4),
        IpAddr::V6(v6) => Err(format!("an IPv6 external address ({v6})")),
    }
}

async fn upnp(local: Ipv4Addr, ports: &[u16]) -> Result<Vec<Lease>, String> {
    let mut options = igd_next::SearchOptions::default();
    options.timeout = Some(REQUEST);
    options.single_search_timeout = Some(REQUEST);
    let gateway = igd_next::aio::tokio::search_gateway(options)
        .await
        .map_err(|e| e.to_string())?;
    let external = v4(gateway.get_external_ip().await.map_err(|e| e.to_string())?)?;
    let lifetime = u32::try_from(LEASE.as_secs()).unwrap_or(u32::MAX);
    let mut leases = Vec::new();
    for &port in ports {
        let added = gateway
            .add_port(
                igd_next::PortMappingProtocol::TCP,
                port,
                SocketAddr::from((local, port)),
                lifetime,
                "kestrel devnet",
            )
            .await;
        if let Err(e) = added {
            remove(leases).await;
            return Err(e.to_string());
        }
        leases.push(Lease {
            protocol: Protocol::Upnp,
            port,
            external: SocketAddrV4::new(external, port),
            lifetime: LEASE,
            inner: Inner::Upnp(gateway.clone()),
        });
    }
    Ok(leases)
}

/// Renews one lease; on success its lifetime is what the gateway granted now.
pub async fn renew(lease: &mut Lease) -> Result<(), String> {
    let renewed = tokio::time::timeout(ATTEMPT, async {
        match &mut lease.inner {
            Inner::Crab(mapping) => mapping
                .renew()
                .await
                .map(|()| Duration::from_secs(u64::from(mapping.lifetime())))
                .map_err(|e| format!("{e:?}")),
            Inner::Upnp(gateway) => gateway
                .add_port(
                    igd_next::PortMappingProtocol::TCP,
                    lease.port,
                    SocketAddr::from((*lease.external.ip(), lease.port)),
                    u32::try_from(LEASE.as_secs()).unwrap_or(u32::MAX),
                    "kestrel devnet",
                )
                .await
                .map(|()| LEASE)
                .map_err(|e| e.to_string()),
        }
    })
    .await
    .map_err(|_| "the gateway did not answer".to_string())??;
    lease.lifetime = renewed;
    Ok(())
}

/// Removes every lease, best effort, within [`ATTEMPT`] in all.
pub async fn remove(leases: Vec<Lease>) {
    let _ = tokio::time::timeout(ATTEMPT, async {
        for lease in leases {
            match lease.inner {
                Inner::Crab(mapping) => {
                    let _ = mapping.try_drop().await;
                }
                Inner::Upnp(gateway) => {
                    let _ = gateway
                        .remove_port(igd_next::PortMappingProtocol::TCP, lease.port)
                        .await;
                }
            }
        }
    })
    .await;
}

/// What a mapped public address means for reaching this node (`node check`).
#[derive(Debug, PartialEq, Eq)]
pub enum Reach {
    /// A public address: peers can dial it.
    Public,
    /// Carrier-grade NAT (`100.64.0.0/10`): the provider shares one address.
    Cgnat,
    /// A private address: another router sits between this one and the internet.
    DoubleNat,
}

pub fn reach(external: Ipv4Addr) -> Reach {
    let [a, b, ..] = external.octets();
    if a == 100 && (64..128).contains(&b) {
        Reach::Cgnat
    } else if external.is_private() || external.is_loopback() || external.is_link_local() {
        Reach::DoubleNat
    } else {
        Reach::Public
    }
}

/// This computer's IPv4 address on its default route (the address a UDP socket would send
/// from; nothing is sent).
pub fn local_ipv4() -> Option<Ipv4Addr> {
    let socket = std::net::UdpSocket::bind("0.0.0.0:0").ok()?;
    socket.connect("192.0.2.1:9").ok()?;
    match socket.local_addr().ok()?.ip() {
        IpAddr::V4(ip) if !ip.is_unspecified() && !ip.is_loopback() => Some(ip),
        _ => None,
    }
}

/// The default route's gateway: Linux's `/proc/net/route`, macOS's `route -n get default`.
pub fn default_gateway() -> Option<Ipv4Addr> {
    if let Ok(table) = std::fs::read_to_string("/proc/net/route") {
        return gateway_from_proc(&table);
    }
    let out = std::process::Command::new("route")
        .args(["-n", "get", "default"])
        .output()
        .ok()?;
    String::from_utf8_lossy(&out.stdout)
        .lines()
        .find_map(|l| l.trim().strip_prefix("gateway:"))
        .and_then(|g| g.trim().parse().ok())
}

/// The first default route's gateway in `/proc/net/route` (little-endian hex).
pub fn gateway_from_proc(table: &str) -> Option<Ipv4Addr> {
    table.lines().skip(1).find_map(|line| {
        let fields: Vec<&str> = line.split_whitespace().collect();
        (fields.get(1) == Some(&"00000000"))
            .then(|| u32::from_str_radix(fields.get(2)?, 16).ok())
            .flatten()
            .map(|g| Ipv4Addr::from(g.to_le_bytes()))
    })
}

#[cfg(test)]
#[path = "portmap_tests.rs"]
mod tests;
