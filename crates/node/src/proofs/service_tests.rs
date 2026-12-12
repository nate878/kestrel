//! P1, P4–P6 through the service: replies the wallet accepts, and how the node stops.

use super::{
    service::{Fault, PANIC_FAULT},
    tests::*,
    *,
};
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _};
use std::collections::BTreeSet;

/// A block above the tip is `expired`; once it commits, the same request to the same node
/// succeeds. A lower block is served as kind 1 against the new tip, and an index past the
/// block's receipts is `invalid`, answered from inside the job.
#[test]
fn expired_then_success_same_node() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(7)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let running = ctx.child("service").spawn(|_| service.run());
        let request = Request::Receipt {
            height: 7,
            index: 1,
        };
        assert_eq!(
            ingress.admit(request.clone(), 0).err(),
            Some(Reply::Expired)
        );
        commit(&store, &blocks[7..8]).await;
        let reply = ingress.admit(request, 0).unwrap().await.unwrap();
        assert_eq!(anchor_height(&reply), Some(7));
        assert_eq!(wallet_receipt(&reply, 7, 1), Some(blocks[7].receipts[1]));
        let reply = ingress
            .admit(
                Request::Receipt {
                    height: 3,
                    index: 2,
                },
                0,
            )
            .unwrap()
            .await
            .unwrap();
        assert_eq!(anchor_height(&reply), Some(7));
        assert_eq!(wallet_receipt(&reply, 3, 2), Some(blocks[3].receipts[2]));
        let past = Request::Receipt {
            height: 7,
            index: 2,
        };
        assert_eq!(
            ingress.admit(past, 0).unwrap().await.unwrap(),
            Reply::Invalid
        );
        drop(ingress);
        assert_eq!(running.await.unwrap(), Ok(()));
    });
}

/// State proofs taken while blocks commit concurrently: each verifies against the header it
/// is sent with (P1, wallet-trust S2), for a present and an absent account.
#[test]
fn state_proof_matches_served_header() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(12)).await;
        let store = shared(&ctx, &blocks, 4).await;
        let (service, ingress) = service(&ctx, &store).await;
        let _running = ctx.child("service").spawn(|_| service.run());
        let committer = ctx.child("commit").spawn({
            let (store, blocks) = (store.clone(), blocks.clone());
            move |ctx| async move {
                for b in &blocks[5..=12] {
                    commit(&store, std::slice::from_ref(b)).await;
                    ctx.sleep(Duration::from_millis(5)).await;
                }
            }
        });
        let mut anchors = BTreeSet::new();
        for _ in 0..20 {
            for account in [key(1), key(9_999)] {
                let request = Request::State {
                    account: account.clone(),
                };
                let reply = ingress.admit(request, 0).unwrap().await.unwrap();
                assert!(wallet_state(&reply, &account).is_some(), "{reply:?}");
                anchors.insert(anchor_height(&reply));
            }
            ctx.sleep(Duration::from_millis(2)).await;
        }
        committer.await.unwrap();
        assert!(
            anchors.len() > 1,
            "requests ran alongside commits: {anchors:?}"
        );
    });
}

/// A proof that fails its own check stops the node, and nothing is sent (P5).
#[test]
fn self_check_failure_halts() {
    run(|ctx| async move {
        let blocks = build(&ctx, "ref", &linear(6)).await;
        let store = shared(&ctx, &blocks, 6).await;
        let (service, ingress) = service(&ctx, &store).await;
        let running = ctx.child("service").spawn(|_| service.run());
        let request = Request::Receipt {
            height: 6,
            index: 0,
        };
        let answer = ingress.admit_faulty(request, Fault::Tamper).unwrap();
        assert!(matches!(running.await.unwrap(), Err(Halt(_))));
        assert!(answer.await.is_err(), "nothing is sent");
    });
}

/// A panic in a builder task reaches the runtime's root, so the node process exits (P6, Q7).
#[test]
fn proof_task_panic_exits_process() {
    let outcome = std::panic::catch_unwind(|| {
        run(|ctx| async move {
            let blocks = build(&ctx, "ref", &linear(2)).await;
            let store = shared(&ctx, &blocks, 2).await;
            let (service, ingress) = service(&ctx, &store).await;
            let running = ctx.child("service").spawn(|_| service.run());
            let request = Request::State { account: key(1) };
            let answer = ingress.admit_faulty(request, Fault::Panic).unwrap();
            let _ = answer.await;
            let _ = running.await;
        })
    });
    let payload = outcome.expect_err("the panic stopped the runtime");
    let message = payload
        .downcast_ref::<&str>()
        .map(|m| m.to_string())
        .or_else(|| payload.downcast_ref::<String>().cloned());
    assert_eq!(
        message.as_deref(),
        Some(PANIC_FAULT),
        "the builder's own panic"
    );
}
