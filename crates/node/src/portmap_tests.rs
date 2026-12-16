//! Network D5 against a fake NAT-PMP gateway on loopback UDP (RFC 6886): it answers PCP with
//! NAT-PMP's unsupported-version reply, so `crab_nat` falls back, as a NAT-PMP router makes
//! it. UPnP is not exercised here: its search would reach this computer's real router.

use std::net::UdpSocket;
use std::sync::{Arc, Mutex};

use super::*;

/// How the fake answers a NAT-PMP map request for `port`: the external port it grants.
type Grant = fn(u16) -> u16;
/// The map requests the fake saw, as (internal port, lifetime).
type Seen = Arc<Mutex<Vec<(u16, u32)>>>;
type Stop = Arc<std::sync::atomic::AtomicBool>;

/// A fake NAT-PMP gateway on 127.0.0.1:5351 until `stop`; it records each map request's
/// (internal port, lifetime).
fn fake(grant: Grant) -> (Seen, Stop, std::thread::JoinHandle<()>) {
    let socket = UdpSocket::bind(("127.0.0.1", crab_nat::GATEWAY_PORT)).unwrap();
    socket
        .set_read_timeout(Some(Duration::from_millis(50)))
        .unwrap();
    let seen = Arc::new(Mutex::new(Vec::new()));
    let stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
    let (log, done) = (seen.clone(), stop.clone());
    let thread = std::thread::spawn(move || {
        let mut buf = [0u8; 1100];
        while !done.load(std::sync::atomic::Ordering::SeqCst) {
            let Ok((n, from)) = socket.recv_from(&mut buf) else {
                continue;
            };
            let reply: Vec<u8> = match (buf[0], buf[1], n) {
                // PCP (version 2): NAT-PMP's "unsupported version".
                (2, op, _) => vec![0, 128 + (op & 0x7f), 0, 1, 0, 0, 0, 0],
                // NAT-PMP external address.
                (0, 0, _) => vec![0, 128, 0, 0, 0, 0, 0, 1, 203, 0, 113, 9],
                // NAT-PMP map TCP.
                (0, 2, 12) => {
                    let internal = u16::from_be_bytes([buf[4], buf[5]]);
                    let lifetime = u32::from_be_bytes([buf[8], buf[9], buf[10], buf[11]]);
                    log.lock().unwrap().push((internal, lifetime));
                    let mut r = vec![0, 130, 0, 0, 0, 0, 0, 1];
                    r.extend_from_slice(&internal.to_be_bytes());
                    let external = if lifetime == 0 { 0 } else { grant(internal) };
                    r.extend_from_slice(&external.to_be_bytes());
                    r.extend_from_slice(&lifetime.min(3_600).to_be_bytes());
                    r
                }
                _ => continue,
            };
            let _ = socket.send_to(&reply, from);
        }
    });
    (seen, stop, thread)
}

/// Stops a fake and waits until its port is free again.
fn finish(stop: &Stop, thread: std::thread::JoinHandle<()>) {
    stop.store(true, std::sync::atomic::Ordering::SeqCst);
    thread.join().unwrap();
}

fn runtime() -> tokio::runtime::Runtime {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
}

/// D5 against one gateway port (5351, so the cases run in order in one test):
/// - both ports map, to the same external ports, at the gateway's public address; a renewal
///   takes the granted lifetime; removal asks a zero lifetime for each;
/// - a mapping to another external port is removed and fails, with every port mapped before;
/// - a gateway that never answers fails within the attempt's bound.
#[test]
fn natpmp_gateway_cases() {
    let local = Ipv4Addr::LOCALHOST;
    let asked = u32::try_from(LEASE.as_secs()).unwrap();

    let (seen, stop, thread) = fake(|p| p);
    runtime().block_on(async {
        let mut leases = crab(local, local, &[40_100, 40_101]).await.unwrap();
        assert_eq!(leases.len(), 2);
        for (lease, port) in leases.iter().zip([40_100, 40_101]) {
            assert_eq!(lease.protocol, Protocol::NatPmp);
            assert_eq!(
                lease.external,
                SocketAddrV4::new([203, 0, 113, 9].into(), port)
            );
            // The gateway granted an hour of the two asked for.
            assert_eq!(lease.lifetime, Duration::from_secs(3_600));
        }
        renew(&mut leases[0]).await.unwrap();
        remove(leases).await;
    });
    finish(&stop, thread);
    let log = seen.lock().unwrap().clone();
    assert!(
        log.contains(&(40_100, asked)) && log.contains(&(40_101, asked)),
        "{log:?}"
    );
    assert!(
        log.contains(&(40_100, 0)) && log.contains(&(40_101, 0)),
        "removed: {log:?}"
    );

    let (seen, stop, thread) = fake(|p| if p == 40_201 { p + 100 } else { p });
    let failed = runtime().block_on(crab(local, local, &[40_200, 40_201]));
    finish(&stop, thread);
    assert!(failed.err().unwrap().contains("another external port"));
    let log = seen.lock().unwrap().clone();
    assert!(
        log.contains(&(40_200, 0)) && log.contains(&(40_201, 0)),
        "{log:?}"
    );

    let silent = UdpSocket::bind(("127.0.0.1", crab_nat::GATEWAY_PORT)).unwrap();
    let started = std::time::Instant::now();
    let failed = runtime()
        .block_on(async { tokio::time::timeout(ATTEMPT, crab(local, local, &[40_300])).await });
    drop(silent);
    assert!(!matches!(failed, Ok(Ok(_))));
    assert!(started.elapsed() <= ATTEMPT + Duration::from_secs(1));
}

#[test]
fn reach_classifies_the_external_address() {
    assert_eq!(reach([203, 0, 113, 9].into()), Reach::Public);
    assert_eq!(reach([100, 72, 1, 2].into()), Reach::Cgnat);
    assert_eq!(reach([192, 168, 1, 1].into()), Reach::DoubleNat);
    assert_eq!(reach([10, 0, 0, 1].into()), Reach::DoubleNat);
}

#[test]
fn gateway_read_from_proc_net_route() {
    let table = "Iface\tDestination\tGateway \tFlags\tRefCnt\tUse\tMetric\tMask\n\
                 eth0\t0005A8C0\t00000000\t0001\t0\t0\t100\t00FFFFFF\n\
                 eth0\t00000000\t0105A8C0\t0003\t0\t0\t100\t00000000\n";
    assert_eq!(gateway_from_proc(table), Some([192, 168, 5, 1].into()));
    assert_eq!(gateway_from_proc("Iface\tDestination\n"), None);
}
