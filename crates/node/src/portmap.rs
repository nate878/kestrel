//! Port mapping on a public devnet (network D5; owner, 2026-12-16): the gateway is asked to map
//! a node's ports (TCP) to the same external ports, by PCP, then NAT-PMP (`crab_nat`), then
//! UPnP-IGD (`igd-next`), each protocol for the whole set or not at all. One request is in
//! flight at a time and each is timed alone ([`REQUEST`]); no request starts once the attempt
//! could not also remove what it holds within [`ATTEMPT`]. Replies are read into fixed buffers
//! (`crab_nat`) or capped at 1 MiB (`igd-next`). A lease whose removal fails, or whose request
//! went unanswered, expires with its lifetime ([`LEASE`] asked). UPnP never touches a forward
//! Kestrel did not create (owner, 2026-12-16, option A): before adding, it reads the router's
//! table (at most [`TABLE_MAX`] entries); a forward of the port to this computer that another
//! made is used but never renewed or removed, one to another device fails. Nothing here stops a
//! node.

use std::net::{IpAddr, Ipv4Addr, SocketAddr, SocketAddrV4};
use std::num::NonZeroU16;
use std::time::{Duration, Instant};

use crab_nat::{InternetProtocol, PortMapping, PortMappingOptions, PortMappingType, TimeoutConfig};

/// The longest one request to the gateway waits.
pub const REQUEST: Duration = Duration::from_secs(2);
/// The longest one attempt takes: discovery, every protocol and the cleanup of a failed one.
pub const ATTEMPT: Duration = Duration::from_secs(15);
/// The lease asked for. A lease nobody removes expires after it.
pub const LEASE: Duration = Duration::from_secs(30 * 60);
/// A shorter grant counts as a failure: renewing it would take a request a minute or more.
pub const SHORTEST: Duration = Duration::from_secs(2 * 60);
/// The most UPnP forwards read before adding; a longer table cannot be checked, so UPnP is not
/// used.
pub const TABLE_MAX: u32 = 16;
/// What Kestrel writes as a UPnP forward's description: how it knows a forward is its own.
const DESCRIPTION: &str = "kestrel devnet";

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
    /// A forward to this computer that someone else made: used, never renewed or removed.
    Manual,
}

/// One mapped port.
pub struct Lease {
    pub protocol: Protocol,
    pub port: u16,
    /// This computer's address and the port.
    pub local: SocketAddrV4,
    /// The gateway's public address and the (same) external port.
    pub external: SocketAddrV4,
    /// What the gateway granted last.
    pub lifetime: Duration,
    inner: Inner,
}

impl Lease {
    /// Whether it is someone else's forward, which Kestrel neither renews nor removes.
    pub fn by_hand(&self) -> bool {
        matches!(self.inner, Inner::Manual)
    }
}

fn timeouts() -> TimeoutConfig {
    // 250 ms, then 500 ms and 1 s: under [`REQUEST`] in all.
    TimeoutConfig {
        initial_timeout: Duration::from_millis(250),
        max_retries: 2,
        max_retry_timeout: Some(Duration::from_secs(1)),
    }
}

fn options(port: NonZeroU16) -> PortMappingOptions {
    PortMappingOptions {
        external_port: Some(port),
        lifetime_seconds: u32::try_from(LEASE.as_secs()).ok(),
        timeout_config: Some(timeouts()),
    }
}

/// One request, timed alone.
async fn timed<T>(request: impl Future<Output = Result<T, String>>) -> Result<T, String> {
    tokio::time::timeout(REQUEST, request)
        .await
        .unwrap_or_else(|_| Err(format!("no answer within {} s", REQUEST.as_secs())))
}

fn nz(port: u16) -> Result<NonZeroU16, String> {
    NonZeroU16::new(port).ok_or_else(|| "port 0".to_string())
}

fn v4(ip: IpAddr) -> Result<Ipv4Addr, String> {
    match ip {
        IpAddr::V4(v4) => Ok(v4),
        IpAddr::V6(v6) => Err(format!("an IPv6 external address ({v6})")),
    }
}

/// Maps every one of `ports` from `local` through `gateway` by the first protocol that maps
/// them all, each to the same external port, within [`ATTEMPT`]; a protocol that maps some is
/// cleaned up before the next is tried.
pub async fn map(gateway: Ipv4Addr, local: Ipv4Addr, ports: &[u16]) -> Result<Vec<Lease>, String> {
    // The last request may start just before the deadline; the cleanup follows it.
    let cleanup = REQUEST * u32::try_from(ports.len() + 1).unwrap_or(u32::MAX);
    let deadline = Instant::now() + ATTEMPT.saturating_sub(cleanup);
    let mut why = Vec::new();
    for protocol in [Protocol::Pcp, Protocol::NatPmp, Protocol::Upnp] {
        if Instant::now() >= deadline {
            why.push(format!("{protocol}: out of time"));
            continue;
        }
        let mut held = Vec::new();
        let mapped = match protocol {
            Protocol::Upnp => upnp(local, ports, deadline, &mut held).await,
            _ => crab(protocol, gateway, local, ports, deadline, &mut held).await,
        };
        match mapped {
            Ok(()) => return Ok(held),
            Err(e) => {
                why.push(format!("{protocol}: {e}"));
                // A cleanup that failed stops the fallback: its leases must not be hidden
                // behind a later success.
                if let Err(left) = remove(held).await {
                    why.push(left);
                    break;
                }
            }
        }
    }
    Err(why.join("; "))
}

/// Pushes each lease into `held` as soon as it exists, then checks it.
async fn crab(
    protocol: Protocol,
    gateway: Ipv4Addr,
    local: Ipv4Addr,
    ports: &[u16],
    deadline: Instant,
    held: &mut Vec<Lease>,
) -> Result<(), String> {
    let external = match protocol {
        Protocol::NatPmp => Some(
            timed(async {
                crab_nat::natpmp::external_address(gateway.into(), Some(timeouts()))
                    .await
                    .map_err(|e| format!("{e:?}"))
            })
            .await?,
        ),
        _ => None,
    };
    for &port in ports {
        if Instant::now() >= deadline {
            return Err("out of time".into());
        }
        let mapping = timed(async {
            match protocol {
                Protocol::Pcp => {
                    let base = crab_nat::pcp::BaseMapRequest::new(
                        gateway.into(),
                        IpAddr::V4(local),
                        InternetProtocol::Tcp,
                        nz(port)?,
                    );
                    crab_nat::pcp::port_mapping(base, None, None, options(nz(port)?))
                        .await
                        .map_err(|e| format!("{e:?}"))
                }
                _ => crab_nat::natpmp::port_mapping(
                    gateway.into(),
                    InternetProtocol::Tcp,
                    nz(port)?,
                    options(nz(port)?),
                )
                .await
                .map_err(|e| format!("{e:?}")),
            }
        })
        .await?;
        let public = match (mapping.mapping_type(), external) {
            (PortMappingType::Pcp { external_ip, .. }, _) => v4(external_ip),
            (PortMappingType::NatPmp, Some(ip)) => Ok(ip),
            (PortMappingType::NatPmp, None) => Err("no external address".into()),
        };
        let granted = mapping.external_port().get();
        let lifetime = Duration::from_secs(u64::from(mapping.lifetime()));
        held.push(Lease {
            protocol,
            port,
            local: SocketAddrV4::new(local, port),
            external: SocketAddrV4::new(
                *public.as_ref().unwrap_or(&Ipv4Addr::UNSPECIFIED),
                granted,
            ),
            lifetime,
            inner: Inner::Crab(mapping),
        });
        public?;
        check(port, granted, lifetime)?;
    }
    Ok(())
}

/// A lease must keep its port and last [`SHORTEST`] at least.
fn check(port: u16, granted: u16, lifetime: Duration) -> Result<(), String> {
    if granted != port {
        return Err(format!("the gateway offered port {granted} for {port}"));
    }
    if lifetime < SHORTEST {
        return Err(format!(
            "the gateway granted {port} for only {} s",
            lifetime.as_secs()
        ));
    }
    Ok(())
}

/// A lease is pushed only once the gateway confirmed it: a port another holder maps is never
/// removed, and an unanswered add expires.
async fn upnp(
    local: Ipv4Addr,
    ports: &[u16],
    deadline: Instant,
    held: &mut Vec<Lease>,
) -> Result<(), String> {
    let mut search = igd_next::SearchOptions::default();
    search.timeout = Some(REQUEST);
    search.single_search_timeout = Some(REQUEST);
    let gateway = timed(async {
        igd_next::aio::tokio::search_gateway(search)
            .await
            .map_err(|e| e.to_string())
    })
    .await?;
    let external = timed(async { gateway.get_external_ip().await.map_err(|e| e.to_string()) })
        .await
        .and_then(v4)?;
    let table = forwards(&gateway, deadline).await?;
    for &port in ports {
        if Instant::now() >= deadline {
            return Err("out of time".into());
        }
        let here = SocketAddrV4::new(local, port);
        let inner = match owner(&table, local, port)? {
            Forward::ByHand => Inner::Manual,
            Forward::Kestrels | Forward::None => {
                add(&gateway, here).await?;
                Inner::Upnp(gateway.clone())
            }
        };
        held.push(Lease {
            protocol: Protocol::Upnp,
            port,
            local: here,
            external: SocketAddrV4::new(external, port),
            lifetime: LEASE,
            inner,
        });
    }
    Ok(())
}

/// Who holds the UPnP forward of `port`, from the router's table.
#[derive(Debug, PartialEq, Eq)]
enum Forward {
    None,
    /// Kestrel's own, from an earlier run: added again (renewed) as Kestrel's.
    Kestrels,
    /// Someone else's, to this computer and port: used as it is.
    ByHand,
}

/// A forward of `port` to another computer or port fails: it is never touched.
fn owner(
    table: &[igd_next::PortMappingEntry],
    local: Ipv4Addr,
    port: u16,
) -> Result<Forward, String> {
    let Some(e) = table
        .iter()
        .find(|e| e.external_port == port && e.protocol == igd_next::PortMappingProtocol::TCP)
    else {
        return Ok(Forward::None);
    };
    if e.internal_client != local.to_string() || e.internal_port != port {
        return Err(format!(
            "port {port} is forwarded to {}:{}",
            e.internal_client, e.internal_port
        ));
    }
    Ok(if e.port_mapping_description == DESCRIPTION {
        Forward::Kestrels
    } else {
        Forward::ByHand
    })
}

/// The router's UPnP forwards, read one request at a time: the whole table of at most
/// [`TABLE_MAX`] entries within the deadline, or an error (nothing is then added).
async fn forwards(
    gateway: &igd_next::aio::Gateway<igd_next::aio::tokio::Tokio>,
    deadline: Instant,
) -> Result<Vec<igd_next::PortMappingEntry>, String> {
    let mut table = Vec::new();
    for index in 0..=TABLE_MAX {
        if Instant::now() >= deadline {
            return Err("out of time reading the router's forwards".into());
        }
        let entry = tokio::time::timeout(REQUEST, gateway.get_generic_port_mapping_entry(index))
            .await
            .map_err(|_| format!("no answer within {} s", REQUEST.as_secs()))?;
        match entry {
            Ok(_) if index == TABLE_MAX => {
                return Err(format!("the router has over {TABLE_MAX} forwards to check"));
            }
            Ok(e) => table.push(e),
            Err(igd_next::GetGenericPortMappingEntryError::SpecifiedArrayIndexInvalid) => break,
            Err(e) => return Err(format!("cannot read the router's forwards: {e}")),
        }
    }
    Ok(table)
}

async fn add(
    gateway: &igd_next::aio::Gateway<igd_next::aio::tokio::Tokio>,
    local: SocketAddrV4,
) -> Result<(), String> {
    timed(async {
        gateway
            .add_port(
                igd_next::PortMappingProtocol::TCP,
                local.port(),
                SocketAddr::V4(local),
                u32::try_from(LEASE.as_secs()).unwrap_or(u32::MAX),
                DESCRIPTION,
            )
            .await
            .map_err(|e| e.to_string())
    })
    .await
}

/// Renews one lease (one request); it must keep its port and last [`SHORTEST`].
pub async fn renew(lease: &mut Lease) -> Result<(), String> {
    let port = lease.port;
    let (granted, lifetime) = match &mut lease.inner {
        Inner::Crab(mapping) => {
            timed(async { mapping.renew().await.map_err(|e| format!("{e:?}")) }).await?;
            (
                mapping.external_port().get(),
                Duration::from_secs(u64::from(mapping.lifetime())),
            )
        }
        Inner::Upnp(gateway) => {
            add(gateway, lease.local).await?;
            (port, LEASE)
        }
        Inner::Manual => return Ok(()),
    };
    // A rejected grant leaves the lifetime last accepted.
    check(port, granted, lifetime)?;
    lease.lifetime = lifetime;
    Ok(())
}

/// Removes every lease, one request each; says which could not be removed (they expire).
pub async fn remove(leases: Vec<Lease>) -> Result<(), String> {
    let mut left = Vec::new();
    for lease in leases {
        let (port, lifetime) = (lease.port, lease.lifetime);
        let removed = match lease.inner {
            Inner::Crab(mapping) => {
                timed(async { mapping.try_drop().await.map_err(|(e, _)| format!("{e:?}")) }).await
            }
            Inner::Upnp(gateway) => {
                timed(async {
                    gateway
                        .remove_port(igd_next::PortMappingProtocol::TCP, port)
                        .await
                        .map_err(|e| e.to_string())
                })
                .await
            }
            Inner::Manual => Ok(()),
        };
        if let Err(e) = removed {
            left.push(format!(
                "port {port} stays mapped until it expires within {} min ({e})",
                lifetime.as_secs().div_ceil(60)
            ));
        }
    }
    if left.is_empty() {
        Ok(())
    } else {
        Err(left.join("; "))
    }
}

/// The router's public address and the protocol that told it, mapping nothing (`node check`):
/// NAT-PMP, then UPnP, each request timed alone. PCP has no such question.
pub async fn external(gateway: Ipv4Addr) -> Result<(Ipv4Addr, Protocol), String> {
    let natpmp = timed(async {
        crab_nat::natpmp::external_address(gateway.into(), Some(timeouts()))
            .await
            .map_err(|e| format!("{e:?}"))
    })
    .await;
    let natpmp = match natpmp {
        Ok(ip) => return Ok((ip, Protocol::NatPmp)),
        Err(e) => e,
    };
    let mut search = igd_next::SearchOptions::default();
    search.timeout = Some(REQUEST);
    search.single_search_timeout = Some(REQUEST);
    let upnp = async {
        let found = timed(async {
            igd_next::aio::tokio::search_gateway(search)
                .await
                .map_err(|e| e.to_string())
        })
        .await?;
        timed(async { found.get_external_ip().await.map_err(|e| e.to_string()) })
            .await
            .and_then(v4)
    }
    .await;
    upnp.map(|ip| (ip, Protocol::Upnp))
        .map_err(|u| format!("NAT-PMP: {natpmp}; UPnP: {u}"))
}

/// What a mapped external address means for reaching this node (`node check`).
#[derive(Debug, PartialEq, Eq)]
pub enum Reach {
    /// A global address: peers can dial it.
    Public,
    /// Carrier-grade NAT (`100.64.0.0/10`): the provider shares one address.
    Cgnat,
    /// Any other address that is not global (Commonware's `is_global`): another router sits
    /// between this one and the internet.
    DoubleNat,
}

pub fn reach(external: Ipv4Addr) -> Reach {
    let [a, b, ..] = external.octets();
    if a == 100 && (64..128).contains(&b) {
        Reach::Cgnat
    } else if commonware_utils::IpAddrExt::is_global(&IpAddr::V4(external))
        && !external.is_multicast()
    {
        Reach::Public
    } else {
        Reach::DoubleNat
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
    // macOS: `route`, waited for at most [`REQUEST`], its output capped.
    let mut child = std::process::Command::new("route")
        .args(["-n", "get", "default"])
        .stdout(std::process::Stdio::piped())
        .stderr(std::process::Stdio::null())
        .spawn()
        .ok()?;
    let started = Instant::now();
    while child.try_wait().ok()?.is_none() {
        if started.elapsed() > REQUEST {
            let _ = child.kill();
            let _ = child.wait();
            return None;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let mut out = Vec::new();
    std::io::Read::read_to_end(
        &mut std::io::Read::take(child.stdout.take()?, 64 * 1024),
        &mut out,
    )
    .ok()?;
    String::from_utf8_lossy(&out)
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
