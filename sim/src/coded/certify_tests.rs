//! The certification worker outlives the request that asked for it (Codex 2d3 round 1).

use std::time::Duration;

use commonware_consensus::types::Height;
use commonware_cryptography::{Digested, Digestible as _};
use commonware_runtime::{Clock as _, Runner as _, Spawner as _, Supervisor as _, deterministic};
use futures::channel::oneshot;

use super::{Certifier, Request};
use crate::coded::block::PayBlock;
use crate::coded::exec::{self, Member, Oracle};
use crate::committee::Validators;

/// A request whose task is aborted mid-charge, as consensus drops a verification past its
/// timeout: the worker keeps the store for the whole charge, then leaves it usable and holding
/// the block.
#[test]
fn worker_outlives_an_aborted_request() {
    deterministic::Runner::default().start(|ctx| async move {
        let oracle = Oracle::new(ctx.child("oracle")).await;
        let member = Member::default();
        let _deliveries = exec::spawn(ctx.child("exec"), 0, oracle.clone(), member.clone(), None);
        while member.tip().is_none() {
            ctx.sleep(Duration::from_millis(10)).await;
        }
        let cost = Duration::from_secs(1);
        let certifier = Certifier::start(ctx.child("node"), oracle.clone(), member.clone(), cost);

        let genesis = PayBlock::genesis(Validators::equal(4).keys[0].clone());
        let height = Height::new(1);
        let child = PayBlock::new(
            genesis.context.clone(),
            genesis.digest(),
            height,
            250,
            0,
            0,
            1,
        );
        let child = Digested::precomputed(child.clone(), child.digest());
        let chain = vec![
            Digested::precomputed(genesis.clone(), genesis.digest()),
            child.clone(),
        ];
        let requests = certifier.requests.clone();
        let requester = ctx.child("verify").spawn(move |_| async move {
            let (reply, answer) = oneshot::channel();
            requests.unbounded_send(Request { chain, reply }).unwrap();
            let _ = answer.await;
        });

        ctx.sleep(Duration::from_millis(500)).await;
        requester.abort();
        ctx.sleep(Duration::from_millis(400)).await;
        assert!(member.store.try_write().is_err(), "the charge ended early");
        ctx.sleep(Duration::from_millis(200)).await;
        let block = oracle.built(&child.digest()).await.expect("built");
        assert!(certifier.holds(&block).await, "the store lost the block");
        assert!(member.store.try_write().is_ok());
    });
}
