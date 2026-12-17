//! Network D5 against a fake NAT-PMP gateway on loopback UDP (RFC 6886). It answers PCP with
//! NAT-PMP's unsupported-version reply, or not at all, as NAT-PMP-only routers do. Only
//! successful mappings go through [`map`]: a failed one would fall through to UPnP, whose
//! search reaches this computer's real network, so failures call the protocol step directly.

use std::net::UdpSocket;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use super::*;

/// A global address for the fake's external address (not a documentation range, which
/// Commonware's `is_global` rejects).
const PUBLIC: [u8; 4] = [81, 2, 69, 160];

/// For a map request of (internal port, asked lifetime, how many requests came before for that
/// port): the (external port, lifetime) granted.
type Grant = Box<dyn Fn(u16, u32, usize) -> (u16, u32) + Send>;
/// The map requests the fake saw, as (internal port, asked lifetime).
type Seen = Arc<Mutex<Vec<(u16, u32)>>>;

struct Fake {
    seen: Seen,
    stop: Arc<AtomicBool>,
    thread: Option<std::thread::JoinHandle<()>>,
}

impl Fake {
    /// A fake gateway on 127.0.0.1:5351; `pcp` is whether it answers PCP (with NAT-PMP's
    /// unsupported version) or ignores it.
    fn start(pcp: bool, grant: Grant) -> Self {
        let socket = UdpSocket::bind(("127.0.0.1", crab_nat::GATEWAY_PORT)).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_millis(50)))
            .unwrap();
        let seen: Seen = Arc::default();
        let stop = Arc::new(AtomicBool::new(false));
        let (log, done) = (seen.clone(), stop.clone());
        let thread = std::thread::spawn(move || {
            let mut buf = [0u8; 1100];
            while !done.load(Ordering::SeqCst) {
                let Ok((n, from)) = socket.recv_from(&mut buf) else {
                    continue;
                };
                let reply: Vec<u8> = match (buf[0], buf[1], n) {
                    (2, op, _) if pcp => vec![0, 128 + (op & 0x7f), 0, 1, 0, 0, 0, 0],
                    (0, 0, _) => [&[0, 128, 0, 0, 0, 0, 0, 1][..], &PUBLIC].concat(),
                    (0, 2, 12) => {
                        let internal = u16::from_be_bytes([buf[4], buf[5]]);
                        let asked = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
                        let mut log = log.lock().unwrap();
                        let before = log
                            .iter()
                            .filter(|(p, l)| *p == internal && *l != 0)
                            .count();
                        log.push((internal, asked));
                        let (external, lifetime) = if asked == 0 {
                            (0, 0)
                        } else {
                            grant(internal, asked, before)
                        };
                        let mut r = vec![0, 130, 0, 0, 0, 0, 0, 1];
                        r.extend_from_slice(&internal.to_be_bytes());
                        r.extend_from_slice(&external.to_be_bytes());
                        r.extend_from_slice(&lifetime.to_be_bytes());
                        r
                    }
                    _ => continue,
                };
                let _ = socket.send_to(&reply, from);
            }
        });
        Self {
            seen,
            stop,
            thread: Some(thread),
        }
    }

    /// Stops the fake, frees its port, and returns what it saw.
    fn finish(mut self) -> Vec<(u16, u32)> {
        self.stop.store(true, Ordering::SeqCst);
        if let Some(t) = self.thread.take() {
            t.join().unwrap();
        }
        self.seen.lock().unwrap().clone()
    }
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

fn honest() -> Grant {
    Box::new(|port, asked, _| (port, asked))
}

const LOCAL: Ipv4Addr = Ipv4Addr::LOCALHOST;

fn far() -> Instant {
    Instant::now() + ATTEMPT
}

fn asked() -> u32 {
    u32::try_from(LEASE.as_secs()).unwrap()
}

/// D5 against one gateway port (5351), so the cases run in order in one test.
#[test]
fn natpmp_gateway_cases() {
    // PCP refused: both ports by NAT-PMP, to the same external ports at the gateway's public
    // address; renewed; both removed.
    let fake = Fake::start(true, honest());
    runtime().block_on(async {
        let mut leases = map(LOCAL, LOCAL, &[40_100, 40_101]).await.unwrap();
        assert_eq!(leases.len(), 2);
        for (lease, port) in leases.iter().zip([40_100, 40_101]) {
            assert_eq!(lease.protocol, Protocol::NatPmp);
            assert_eq!(lease.external, SocketAddrV4::new(PUBLIC.into(), port));
            assert_eq!(lease.local, SocketAddrV4::new(LOCAL, port));
            assert_eq!(lease.lifetime, LEASE);
        }
        renew(&mut leases[0]).await.unwrap();
        remove(leases).await.unwrap();
    });
    let log = fake.finish();
    for port in [40_100, 40_101] {
        assert!(log.contains(&(port, asked())), "{log:?}");
        assert!(log.contains(&(port, 0)), "removed: {log:?}");
    }
    assert_eq!(
        log.iter().filter(|e| **e == (40_100, asked())).count(),
        2,
        "renewed"
    );

    // PCP silent (no answer at all): NAT-PMP is still tried, and maps both.
    let fake = Fake::start(false, honest());
    let started = Instant::now();
    let leases = runtime()
        .block_on(map(LOCAL, LOCAL, &[40_150, 40_151]))
        .unwrap();
    assert!(leases.iter().all(|l| l.protocol == Protocol::NatPmp));
    assert!(started.elapsed() < ATTEMPT);
    runtime().block_on(remove(leases)).unwrap();
    fake.finish();

    // Another external port for the second port: both leases are held, so both are removed.
    let fake = Fake::start(
        true,
        Box::new(|p, a, _| (if p == 40_201 { p + 100 } else { p }, a)),
    );
    let failed = runtime().block_on(async {
        let mut held = Vec::new();
        let r = crab(
            Protocol::NatPmp,
            LOCAL,
            LOCAL,
            &[40_200, 40_201],
            far(),
            &mut held,
        )
        .await;
        assert_eq!(held.len(), 2);
        remove(held).await.unwrap();
        r
    });
    assert!(failed.unwrap_err().contains("offered port 40301"));
    let log = fake.finish();
    assert!(
        log.contains(&(40_200, 0)) && log.contains(&(40_201, 0)),
        "{log:?}"
    );

    // A grant under two minutes fails.
    let fake = Fake::start(true, Box::new(|p, _, _| (p, 60)));
    let failed = runtime().block_on(async {
        let mut held = Vec::new();
        let r = crab(Protocol::NatPmp, LOCAL, LOCAL, &[40_250], far(), &mut held).await;
        remove(held).await.unwrap();
        r
    });
    assert!(failed.unwrap_err().contains("only 60 s"));
    fake.finish();

    // A renewal that moves the port fails.
    let fake = Fake::start(
        true,
        Box::new(|p, a, before| (if before > 0 { p + 1 } else { p }, a)),
    );
    let renewed = runtime().block_on(async {
        let mut held = Vec::new();
        crab(Protocol::NatPmp, LOCAL, LOCAL, &[40_270], far(), &mut held)
            .await
            .unwrap();
        let r = renew(&mut held[0]).await;
        // The rejected grant leaves the lifetime last accepted.
        assert_eq!(held[0].lifetime, LEASE);
        remove(held).await.unwrap();
        r
    });
    assert!(renewed.unwrap_err().contains("offered port 40271"));
    fake.finish();

    // A silent gateway: each protocol step fails within one request's bound, holding nothing.
    let silent = UdpSocket::bind(("127.0.0.1", crab_nat::GATEWAY_PORT)).unwrap();
    for protocol in [Protocol::Pcp, Protocol::NatPmp] {
        let started = Instant::now();
        let mut held = Vec::new();
        let r = runtime().block_on(crab(protocol, LOCAL, LOCAL, &[40_300], far(), &mut held));
        assert!(r.is_err() && held.is_empty());
        assert!(started.elapsed() <= REQUEST + Duration::from_millis(500));
    }
    drop(silent);
}

#[test]
fn reach_classifies_the_external_address() {
    assert_eq!(reach(PUBLIC.into()), Reach::Public);
    assert_eq!(reach([100, 72, 1, 2].into()), Reach::Cgnat);
    for private in [
        [224, 0, 0, 9],
        [192, 168, 1, 1],
        [10, 0, 0, 1],
        [0, 0, 0, 0],
        [203, 0, 113, 9],
    ] {
        assert_eq!(reach(private.into()), Reach::DoubleNat, "{private:?}");
    }
}

#[test]
fn gateway_read_from_proc_net_route() {
    let table = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\n\
                 eth0\t0005A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\n\
                 eth0\t00000000\t0105A8C0\t0003\t0\t0\t100\t00000000\n";
    assert_eq!(gateway_from_proc(table), Some([192, 168, 5, 1].into()));
    assert_eq!(gateway_from_proc("Iface\tDestination\n"), None);
}

/// Option A (owner, 2026-12-16): UPnP never touches a forward Kestrel did not create.
#[test]
fn upnp_leaves_others_forwards_alone() {
    let entry = |port, client: &str, internal, description: &str| igd_next::PortMappingEntry {
        remote_host: String::new(),
        external_port: port,
        protocol: igd_next::PortMappingProtocol::TCP,
        internal_port: internal,
        internal_client: client.into(),
        enabled: true,
        port_mapping_description: description.into(),
        lease_duration: 0,
    };
    let me = Ipv4Addr::new(192, 168, 1, 20);
    let table = vec![
        entry(30_000, "192.168.1.20", 30_000, "my game"),
        entry(30_001, "192.168.1.20", 30_001, DESCRIPTION),
        entry(30_002, "192.168.1.30", 30_002, DESCRIPTION),
        entry(30_003, "192.168.1.20", 40_003, "other"),
    ];
    assert_eq!(owner(&table, me, 30_000), Ok(Forward::ByHand));
    assert_eq!(owner(&table, me, 30_001), Ok(Forward::Kestrels));
    assert!(
        owner(&table, me, 30_002)
            .unwrap_err()
            .contains("192.168.1.30")
    );
    assert!(owner(&table, me, 30_003).is_err());
    assert_eq!(owner(&table, me, 30_004), Ok(Forward::None));
}
