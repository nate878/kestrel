//! The running node's port mapping (network D5): it owns its leases. Once the node runs (its
//! first height report, after its networks are up), it maps both ports, renews them at half
//! the shortest granted lifetime, and maps afresh 10 minutes after a failed mapping, or at the
//! next half-life after a failed renewal. On SIGINT or SIGTERM it removes them and exits with
//! failure; when the node stops on its own, nothing more runs and the leases expire
//! ([`portmap::LEASE`]). Each change is logged once; nothing here stops the node.

use std::pin::pin;
use std::time::Duration;

use commonware_runtime::{Clock as _, tokio::Context};
use futures::future::{Either, select};
use kestrel_node::portmap::{self, Lease};

/// How long after a failed mapping it is tried again.
const RETRY: Duration = Duration::from_secs(10 * 60);

/// Holds node `index`'s mappings of `ports`, from when `running` fires until a signal.
pub async fn hold(
    context: Context,
    index: usize,
    ports: [u16; 2],
    running: futures::channel::oneshot::Receiver<()>,
) {
    // Registered before anything is mapped, so no signal finds a lease unheld.
    let mut signal = pin!(signals());
    match select(running, signal.as_mut()).await {
        Either::Left((Ok(()), _)) => {}
        // The node stopped before it ran: nothing to map.
        Either::Left((Err(_), _)) => return,
        Either::Right(_) => {
            crate::output::out(&format!("node {index}: stopped by a signal"));
            std::process::exit(1);
        }
    }
    let mut leases: Vec<Lease> = Vec::new();
    let mut last = String::new();
    loop {
        let (said, next) = if leases.is_empty() {
            match map(ports).await {
                Ok(mapped) => {
                    let next = half(&mapped);
                    leases = mapped;
                    (mapped_text(&leases), next)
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
                    let next = half(&leases);
                    let left = portmap::remove(std::mem::take(&mut leases)).await.err();
                    let left = left.map(|l| format!("; {l}")).unwrap_or_default();
                    (
                        format!(
                            "renewing the port mapping failed ({e}){left}; mapping afresh later"
                        ),
                        next,
                    )
                }
            }
        };
        if said != last {
            crate::output::out(&format!("node {index}: {said}"));
            last = said;
        }
        let timer = pin!(context.sleep(next));
        if let Either::Right(_) = select(timer, signal.as_mut()).await {
            let held = !leases.is_empty();
            let outcome = match portmap::remove(leases).await {
                Ok(()) if held => "; ports unmapped".to_string(),
                Ok(()) => String::new(),
                Err(left) => format!("; {left}"),
            };
            crate::output::out(&format!("node {index}: stopped by a signal{outcome}"));
            std::process::exit(1);
        }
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

/// Half the shortest lease: at least a minute, as a lease under [`portmap::SHORTEST`] fails.
fn half(leases: &[Lease]) -> Duration {
    leases.iter().map(|l| l.lifetime / 2).min().unwrap_or(RETRY)
}

/// `ports 30000 and 30001 mapped by NAT-PMP at 81.2.69.160`.
pub fn mapped_text(leases: &[Lease]) -> String {
    let ports: Vec<String> = leases.iter().map(|l| l.port.to_string()).collect();
    let (protocol, ip) = leases
        .first()
        .map(|l| (l.protocol.to_string(), l.external.ip().to_string()))
        .unwrap_or_default();
    let by_hand = if leases.iter().any(Lease::by_hand) {
        " (forwarded by hand; left as it is)"
    } else {
        ""
    };
    format!(
        "ports {} mapped by {protocol} at {ip}{by_hand}",
        ports.join(" and ")
    )
}

/// Resolves on SIGINT or SIGTERM (Unix), registered when first called; elsewhere on Ctrl-C.
fn signals() -> impl Future<Output = ()> {
    #[cfg(unix)]
    {
        use ::tokio::signal::unix::{SignalKind, signal};
        let interrupt = signal(SignalKind::interrupt());
        let terminate = signal(SignalKind::terminate());
        async move {
            // Whichever registered is kept; with neither, the signals' defaults stop the process.
            match (interrupt, terminate) {
                (Ok(mut i), Ok(mut t)) => {
                    let _ = select(pin!(i.recv()), pin!(t.recv())).await;
                }
                (Ok(mut one), Err(_)) | (Err(_), Ok(mut one)) => {
                    let _ = one.recv().await;
                }
                (Err(_), Err(_)) => futures::future::pending::<()>().await,
            }
        }
    }
    #[cfg(not(unix))]
    async {
        let _ = ::tokio::signal::ctrl_c().await;
    }
}
