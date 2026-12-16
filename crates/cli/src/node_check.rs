//! `kestrel node check <dir> <i>` (network D5; plan P-7): node i's port mapping and a TCP
//! connection to each port of every other node, each on its own line. A mapping is a mapping,
//! not proof that the internet reaches this computer: the other machine's check is that proof.

use std::net::{Ipv4Addr, SocketAddr, TcpListener, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use commonware_runtime::{Runner as _, tokio};
use kestrel_node::config::{Devnet, NodeEntry, dial, shown};
use kestrel_node::portmap::{self, Reach};

use crate::ui::{self, Ink};

/// The longest a connection to another node waits.
const CONNECT: Duration = Duration::from_secs(3);

pub fn check(dir: &Path, index: usize) -> ExitCode {
    let ink = Ink::of(crate::output::Stream::Out);
    let devnet = match Devnet::load(dir, crate::output::devnet()) {
        Ok(d) => d,
        Err(e) => {
            crate::output::err(&ui::error(ink, &format!("The devnet: {e}."), ui::width()));
            return ExitCode::FAILURE;
        }
    };
    let Some(me) = devnet.nodes.get(index) else {
        let n = devnet.nodes.len();
        crate::output::err(&ui::error(
            ink,
            &format!("The devnet has nodes 0 to {}.", n.saturating_sub(1)),
            ui::width(),
        ));
        return ExitCode::FAILURE;
    };
    if !devnet.public() {
        crate::output::out(&ui::ok(
            ink,
            "This devnet runs on this computer only: nothing to map.",
        ));
        return ExitCode::SUCCESS;
    }
    let mut good = true;
    for line in mapping(me) {
        good &= !line.starts_with('✗');
        crate::output::out(&mark(ink, &line));
    }
    for line in connections(&devnet, index) {
        good &= !line.starts_with('✗');
        crate::output::out(&mark(ink, &line));
    }
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

fn mark(ink: Ink, line: &str) -> String {
    match line.split_at(line.char_indices().nth(1).map_or(line.len(), |(i, _)| i)) {
        ("✔", rest) => ui::ok(ink, rest.trim_start()),
        ("!", rest) => ui::warn(ink, rest.trim_start()),
        ("✗", rest) => ui::bad(ink, rest.trim_start()),
        _ => line.to_string(),
    }
}

/// The mapping lines: maps both ports, reports, and removes the mapping again (the running
/// node owns its own). Nothing is mapped when the node runs here (its port is in use).
fn mapping(me: &NodeEntry) -> Vec<String> {
    let ports = [me.consensus, me.ingress];
    if ports
        .iter()
        .any(|&p| TcpListener::bind((Ipv4Addr::UNSPECIFIED, p)).is_err())
    {
        return vec![format!(
            "! Port {} or {} is in use, so the node runs here: its log shows its port mapping.",
            ports[0], ports[1]
        )];
    }
    let (Some(gateway), Some(local)) = (portmap::default_gateway(), portmap::local_ipv4()) else {
        return vec!["✗ No router found: this computer has no default route.".into()];
    };
    let mapped = tokio::Runner::default().start(|_| async move {
        let mapped = portmap::map(gateway, local, &ports).await;
        let line = mapped
            .as_ref()
            .map(|l| crate::node_map::mapped_text(l))
            .map_err(Clone::clone);
        let external = mapped
            .as_ref()
            .ok()
            .and_then(|l| l.first())
            .map(|l| *l.external.ip());
        if let Ok(leases) = mapped {
            portmap::remove(leases).await;
        }
        (line, external)
    });
    match mapped {
        (Ok(said), Some(ip)) => judged(me, &said, ip, local, ports),
        (Err(e), _) | (Ok(e), None) => vec![
            format!("✗ The router mapped no ports ({e})."),
            format!(
                "! Turn on UPnP or NAT-PMP in the router's settings. Last resort: forward TCP ports {} and {} to {local}.",
                ports[0], ports[1]
            ),
        ],
    }
}

fn judged(
    me: &NodeEntry,
    said: &str,
    ip: Ipv4Addr,
    local: Ipv4Addr,
    ports: [u16; 2],
) -> Vec<String> {
    match portmap::reach(ip) {
        Reach::Public => {
            let mut lines = vec![format!("✔ Reachable from the internet: {said}.")];
            if me
                .host
                .as_deref()
                .is_some_and(|h| h != ip.to_string() && h != local.to_string())
            {
                lines.push(format!(
                    "! devnet.json gives this node's host as {}, but the internet sees this computer at {ip}.",
                    me.host.as_deref().unwrap_or_default()
                ));
            }
            lines
        }
        Reach::Cgnat => vec![format!(
            "✗ Your provider shares one public address among many homes (carrier-grade NAT; the router got {ip}), so no mapping can open ports {} and {}. A relay comes later; until then run this node where there is a public IPv4 address.",
            ports[0], ports[1]
        )],
        Reach::DoubleNat => vec![format!(
            "✗ Another router sits between this one and the internet (the router's outside address {ip} is private). Turn on UPnP on the outer router too, or set this router to bridge mode."
        )],
    }
}

/// One line per port of every other node: whether a TCP connection completes within 3 s.
fn connections(devnet: &Devnet, index: usize) -> Vec<String> {
    let targets: Vec<(usize, String, Option<SocketAddr>)> = devnet
        .nodes
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != index)
        .flat_map(|(j, n)| [n.consensus, n.ingress].map(|p| (j, n.host.clone(), p)))
        .map(|(j, host, port)| {
            let address = dial(host.as_deref(), port).ok();
            let shown = address
                .as_ref()
                .map_or_else(|| format!("{host:?}:{port}"), shown);
            let socket = address.and_then(|a| match a {
                commonware_p2p::Address::Symmetric(s) => Some(s),
                _ => None,
            });
            (j, shown, socket)
        })
        .collect();
    std::thread::scope(|scope| {
        let probes: Vec<_> = targets
            .iter()
            .map(|(j, shown, socket)| {
                scope.spawn(move || {
                    let reached = socket
                        .ok_or_else(|| "not an IPv4 address".to_string())
                        .and_then(|s| {
                            TcpStream::connect_timeout(&s, CONNECT).map_err(|e| e.to_string())
                        });
                    match reached {
                        Ok(_) => format!("✔ node {j} at {shown} reachable"),
                        Err(e) => format!("✗ node {j} at {shown}: {e}"),
                    }
                })
            })
            .collect();
        probes
            .into_iter()
            .map(|p| {
                p.join()
                    .unwrap_or_else(|_| "✗ a connection check failed".into())
            })
            .collect()
    })
}
