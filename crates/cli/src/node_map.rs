//! The running node's port mapping (network D5): it owns its leases, maps both ports when it
//! starts, renews them at half the lifetime the gateway granted, retries a failed mapping or
//! renewal later, and removes them when the node stops or on SIGINT or SIGTERM, then exits.
//! A failure is logged once per change and never stops the node.

use std::pin::pin;
use std::time::Duration;

use commonware_runtime::{Clock as _, tokio::Context};
use futures::future::{Either, select};
use kestrel_node::portmap::{self, Lease};

/// How long after a failed mapping it is tried again.
const RETRY: Duration = Duration::from_secs(10 * 60);
/// The shortest wait between renewals, whatever lifetime the gateway granted.
const FLOOR: Duration = Duration::from_secs(60);

/// Holds node `index`'s mappings of `ports` until `stopped` fires (the node stopped) or a
/// signal arrives; either way it removes them, and on a signal it exits the process.
pub async fn hold(
    context: Context,
    index: usize,
    ports: [u16; 2],
    mut stopped: futures::channel::oneshot::Receiver<()>,
) {
    let mut signal = pin!(signalled());
    let mut leases: Vec<Lease> = Vec::new();
    let mut wait = Duration::ZERO;
    let mut last = String::new();
    loop {
        let timer = pin!(context.sleep(wait));
        match select(timer, select(signal.as_mut(), &mut stopped)).await {
            Either::Left(_) => {}
            Either::Right((Either::Left(_), _)) => {
                let unmapped = if leases.is_empty() {
                    ""
                } else {
                    "; ports unmapped"
                };
                portmap::remove(leases).await;
                crate::output::out(&format!("node {index}: stopped by a signal{unmapped}"));
                std::process::exit(0);
            }
            Either::Right((Either::Right(_), _)) => {
                portmap::remove(leases).await;
                return;
            }
        }
        let (said, next) = if leases.is_empty() {
            match map(ports).await {
                Ok(mapped) => {
                    let said = mapped_text(&mapped);
                    let next = half(&mapped);
                    leases = mapped;
                    (said, next)
                }
                Err(e) => (
                    format!("no port mapping ({e}); `kestrel node check` says what to do"),
                    RETRY,
                ),
            }
        } else {
            match renew_all(&mut leases).await {
                Ok(()) => (mapped_text(&leases), half(&leases)),
                Err(e) => {
                    // Mapped afresh at the next half-life (D5).
                    let next = half(&leases);
                    portmap::remove(std::mem::take(&mut leases)).await;
                    (
                        format!("renewing the port mapping failed ({e}); trying again"),
                        next,
                    )
                }
            }
        };
        if said != last {
            crate::output::out(&format!("node {index}: {said}"));
            last = said;
        }
        wait = next;
    }
}

async fn map(ports: [u16; 2]) -> Result<Vec<Lease>, String> {
    let gateway = portmap::default_gateway().ok_or("no default gateway")?;
    let local = portmap::local_ipv4().ok_or("no local IPv4 address")?;
    portmap::map(gateway, local, &ports).await
}

async fn renew_all(leases: &mut [Lease]) -> Result<(), String> {
    for lease in leases {
        portmap::renew(lease).await?;
    }
    Ok(())
}

fn half(leases: &[Lease]) -> Duration {
    let shortest = leases.iter().map(|l| l.lifetime).min().unwrap_or(RETRY * 2);
    (shortest / 2).max(FLOOR)
}

pub fn mapped_text(leases: &[Lease]) -> String {
    let ports: Vec<String> = leases.iter().map(|l| l.port.to_string()).collect();
    let (protocol, ip) = leases
        .first()
        .map(|l| (l.protocol.to_string(), l.external.ip().to_string()))
        .unwrap_or_default();
    format!("ports {} mapped by {protocol} at {ip}", ports.join(" and "))
}

/// Resolves on SIGINT, or SIGTERM on Unix.
async fn signalled() {
    #[cfg(unix)]
    {
        use ::tokio::signal::unix::{SignalKind, signal};
        if let Ok(mut term) = signal(SignalKind::terminate()) {
            let interrupt = pin!(::tokio::signal::ctrl_c());
            let terminate = pin!(term.recv());
            let _ = select(interrupt, terminate).await;
            return;
        }
    }
    let _ = ::tokio::signal::ctrl_c().await;
}
