//! `kestrel node check <dir> <i>` (network D5; plan P-7; owner option A): the router's public
//! address and what it means, then a TCP connection to each port of every other node, each on
//! its own line. It maps nothing; the other machine's check is the proof of reachability.

use std::net::{SocketAddr, TcpStream};
use std::path::Path;
use std::process::ExitCode;
use std::time::Duration;

use commonware_runtime::{Runner as _, tokio};
use kestrel_node::config::{Devnet, NodeEntry, dial, shown};
use kestrel_node::portmap::{self, Reach};

use crate::ui::{self, Ink};

/// The longest a connection to another node waits.
const CONNECT: Duration = Duration::from_secs(3);
/// At most this many connections are tried at once.
const PROBES: usize = 8;

/// One reported line.
enum Line {
    Ok(String),
    Warn(String),
    Bad(String),
    Note(String),
}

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
        let last = devnet.nodes.len().saturating_sub(1);
        let text = format!("The devnet has nodes 0 to {last}.");
        crate::output::err(&ui::error(ink, &text, ui::width()));
        return ExitCode::FAILURE;
    };
    let mut lines = mapping(me);
    lines.extend(connections(&devnet, index));
    let mut good = true;
    for line in lines {
        crate::output::out(&match line {
            Line::Ok(t) => ui::ok(ink, &t),
            Line::Warn(t) => ui::warn(ink, &t),
            Line::Bad(t) => {
                good = false;
                ui::bad(ink, &t)
            }
            Line::Note(t) => ui::note(ink, &t, ui::width()),
        });
    }
    if good {
        ExitCode::SUCCESS
    } else {
        ExitCode::FAILURE
    }
}

/// The router lines: its public address, asked by NAT-PMP or UPnP, mapping nothing (owner,
/// 2026-12-16, option A): the running node maps, and its log says how.
fn mapping(me: &NodeEntry) -> Vec<Line> {
    let public = me
        .host
        .as_deref()
        .and_then(|h| h.parse::<std::net::Ipv4Addr>().ok())
        .is_some_and(|ip| portmap::reach(ip) == Reach::Public);
    if !public {
        return vec![Line::Note(
            "This node is at a loopback or local address: nothing to map.".into(),
        )];
    }
    let ports = [me.consensus, me.ingress];
    let (Some(gateway), Some(local)) = (portmap::default_gateway(), portmap::local_ipv4()) else {
        return vec![Line::Bad(
            "No router found: this computer has no default route.".into(),
        )];
    };
    let asked = tokio::Runner::default().start(|_| async move { portmap::external(gateway).await });
    let (ip, protocol) = match asked {
        Ok(found) => found,
        Err(e) => {
            return vec![
                Line::Bad(format!(
                    "The router answered neither NAT-PMP nor UPnP ({e})."
                )),
                Line::Warn(format!(
                    "Turn on UPnP or NAT-PMP in the router's settings. Last resort: forward TCP ports {} and {} to {local}.",
                    ports[0], ports[1]
                )),
            ];
        }
    };
    match portmap::reach(ip) {
        Reach::Public => {
            let mut lines = vec![
                Line::Ok(format!(
                    "The router answers {protocol} at the public address {ip}"
                )),
                Line::Note(format!(
                    "The node maps ports {} and {} when it starts; its log says how. `kestrel node check` on another machine proves it is reachable.",
                    ports[0], ports[1]
                )),
            ];
            if me.host.as_deref().is_some_and(|h| h != ip.to_string()) {
                lines.push(Line::Warn(format!(
                    "devnet.json gives this node's host as {}, but the internet sees this computer at {ip}.",
                    me.host.as_deref().unwrap_or_default()
                )));
            }
            lines
        }
        Reach::Cgnat => vec![Line::Bad(format!(
            "Your provider shares one public address among many homes (carrier-grade NAT; the router got {ip}), so no mapping opens ports {} and {}. A relay comes later; until then run this node where there is a public IPv4 address.",
            ports[0], ports[1]
        ))],
        Reach::DoubleNat => vec![Line::Bad(format!(
            "Another router sits between this one and the internet (the router's outside address {ip} is not public). Turn on UPnP on the outer router too, or set this router to bridge mode."
        ))],
    }
}

/// One line per port of every other node: whether a TCP connection completes within 3 s, at
/// most [`PROBES`] at a time.
fn connections(devnet: &Devnet, index: usize) -> Vec<Line> {
    let targets: Vec<(usize, String, Option<SocketAddr>)> = devnet
        .nodes
        .iter()
        .enumerate()
        .filter(|(j, _)| *j != index)
        .flat_map(|(j, n)| [n.consensus, n.ingress].map(|p| (j, n.host.clone(), p)))
        .map(|(j, host, port)| match dial(host.as_deref(), port) {
            Ok(commonware_p2p::Address::Symmetric(s)) => (j, s.to_string(), Some(s)),
            Ok(other) => (j, shown(&other), None),
            Err(_) => (j, format!("{}:{port}", host.unwrap_or_default()), None),
        })
        .collect();
    let mut lines = Vec::new();
    for batch in targets.chunks(PROBES) {
        std::thread::scope(|scope| {
            let probes: Vec<_> = batch
                .iter()
                .map(|(j, at, socket)| {
                    let probe = move || -> Line {
                        let reached = socket
                            .ok_or_else(|| "not an IPv4 address".to_string())
                            .and_then(|s| {
                                TcpStream::connect_timeout(&s, CONNECT).map_err(|e| e.to_string())
                            });
                        match reached {
                            Ok(_) => Line::Ok(format!("Node {j} at {at} reachable")),
                            Err(e) => Line::Bad(format!("Node {j} at {at}: {e}")),
                        }
                    };
                    std::thread::Builder::new()
                        .spawn_scoped(scope, probe)
                        .map_err(|e| (*j, at, e))
                })
                .collect();
            for probe in probes {
                lines.push(match probe {
                    Ok(handle) => handle
                        .join()
                        .unwrap_or_else(|_| Line::Bad("A connection check failed.".into())),
                    Err((j, at, e)) => Line::Bad(format!("Node {j} at {at}: cannot check ({e})")),
                });
            }
        });
    }
    lines
}
