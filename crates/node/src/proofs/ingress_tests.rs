//! P2, P3: what ingress drops, answers and queues, with no storage lookup.

use super::{tests::*, *};
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _};

/// A frame over the bound is dropped before decoding and spends none of the aggregate rate.
#[test]
fn oversized_frame_dropped_undecoded() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store = shared(&ctx, &blocks, 2).await;
        let (_service, ingress) = service(&ctx, &store).await;
        for _ in 0..1_000 {
            assert!(!ingress.admit_frame(FRAME_MAX + 1));
        }
        let admitted = (0..1_000)
            .filter(|_| ingress.admit_frame(FRAME_MAX))
            .count();
        assert_eq!(admitted, ADMITTED_PER_SECOND.get() as usize);
    });
}

/// One bucket for all peers: 50 peers sending 10 frames a second each, well under any
/// per-peer rate, are held together to the aggregate rate, second after second.
#[test]
fn aggregate_rate_limits_all_peers() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(2)).await;
        let store = shared(&ctx, &blocks, 2).await;
        let (_service, ingress) = service(&ctx, &store).await;
        for _ in 0..3 {
            let admitted = (0..50 * 10).filter(|_| ingress.admit_frame(64)).count();
            assert_eq!(admitted, ADMITTED_PER_SECOND.get() as usize);
            ctx.sleep(Duration::from_secs(1)).await;
        }
    });
}

/// A height outside [b, tip] is answered `expired` at ingress and takes no queue slot.
#[test]
fn expired_request_rejected_before_queue() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (_service, ingress) = service(&ctx, &store).await;
        for height in [7, 100, 2] {
            let request = Request::Receipt { height, index: 0 };
            assert_eq!(ingress.admit(request, 3).err(), Some(Reply::Expired));
        }
        for _ in 0..QUEUE {
            let request = Request::Receipt {
                height: 6,
                index: 0,
            };
            assert!(ingress.admit(request, 3).is_ok());
        }
    });
}

/// Ingress never touches the store: with a commit holding it, frames and requests are still
/// admitted and queued, and answered once it is released.
#[test]
fn no_lookup_before_admission() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let held = store.write().await;
        assert!(ingress.admit_frame(FRAME_MAX));
        let state = ingress
            .admit(
                Request::State {
                    account: account(1),
                },
                0,
            )
            .unwrap();
        let receipt = ingress
            .admit(
                Request::Receipt {
                    height: 6,
                    index: 0,
                },
                0,
            )
            .unwrap();
        drop(held);
        let _running = ctx.child("service").spawn(|_| service.run());
        assert!(wallet_state(&state.await.unwrap(), &account(1)).is_some());
        assert!(wallet_receipt(&receipt.await.unwrap(), 6, 0).is_some());
    });
}

/// The queue holds [`QUEUE`] jobs; one more is answered `busy`, and the queued ones are served.
#[test]
fn proof_queue_full_answers_busy() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let request = Request::Receipt {
            height: 6,
            index: 0,
        };
        let queued: Vec<_> = (0..QUEUE)
            .map(|_| ingress.admit(request.clone(), 0).unwrap())
            .collect();
        assert_eq!(ingress.admit(request, 0).err(), Some(Reply::Busy));
        let _running = ctx.child("service").spawn(|_| service.run());
        for answer in queued {
            assert!(wallet_receipt(&answer.await.unwrap(), 6, 0).is_some());
        }
    });
}

/// A job still queued at its deadline is answered `busy` without being built; a fresh one is
/// served.
#[test]
fn proof_job_deadline() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let request = Request::Receipt {
            height: 6,
            index: 0,
        };
        let late = ingress.admit(request.clone(), 0).unwrap();
        ctx.sleep(DEADLINE + Duration::from_millis(1)).await;
        let fresh = ingress.admit(request, 0).unwrap();
        let _running = ctx.child("service").spawn(|_| service.run());
        assert_eq!(late.await.unwrap(), Reply::Busy);
        assert!(wallet_receipt(&fresh.await.unwrap(), 6, 0).is_some());
    });
}
