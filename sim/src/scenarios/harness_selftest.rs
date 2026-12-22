//! The harness checks themselves: each place the ledger observes a node's own votes, and a
//! kill that leaves nothing of the node running. A check that cannot trip proves nothing.

use std::time::Duration;

use commonware_codec::Encode as _;
use commonware_consensus::simplex::types::{Artifact, Vote};
use commonware_consensus::types::View;
use commonware_runtime::{Clock as _, IoBuf, Runner as _, Storage as _, Supervisor as _};

use crate::capture::Refusals;
use crate::committee::Validators;
use crate::forge;
use crate::harness::{EPOCH, Sim, runner};
use crate::ledger::D;
use crate::network::Home;
use kestrel_consensus::scheme::Scheme;

/// A node's own live votes are observed where the voter hands them to its batcher, not only
/// on the network: node 0's vote channel is not watched, yet its votes are judged.
#[test]
fn ledger_sees_votes_handed_to_the_batcher() {
    runner(0x5e10, Duration::from_secs(120)).start(|context| async move {
        let mut sim = Sim::new(context.child("sim"), Validators::equal(4), Home::healthy(1)).await;
        sim.start_unwatched(0).await;
        for i in 1..4 {
            sim.start(i).await;
        }
        sim.finalized(&[0, 1, 2, 3], View::new(5)).await;
        assert_eq!(
            sim.ledger.released_by(0),
            0,
            "node 0's channel is not watched"
        );
        let voted = sim.ledger.views_judged(0);
        for view in 1..=5 {
            assert!(
                voted.contains(&View::new(view)),
                "node 0's vote in view {view} was not observed: {voted:?}"
            );
        }
        sim.check(&[]);
    });
}

/// A node's own votes are observed where replay reports them: node 0's journal holds its
/// notarize of A at view 3, the ledger already holds its notarize of B there, and node 0 runs
/// alone with its vote channel unwatched. Replay alone can reveal the conflict.
#[test]
fn ledger_sees_votes_reported_at_replay() {
    runner(0x5e11, Duration::from_secs(120)).start(|context| async move {
        let validators = Validators::equal(4);
        let a = forge::proposal(EPOCH, 3, 2, b"A");
        let b = forge::proposal(EPOCH, 3, 2, b"B");
        let planted = [Artifact::Notarize(forge::notarize(&validators, 0, &a))];
        forge::plant(&context, &validators, 0, EPOCH, &planted).await;
        let earlier = Vote::<Scheme, D>::Notarize(forge::notarize(&validators, 0, &b));

        let mut sim = Sim::new(context.child("sim"), validators, Home::healthy(2)).await;
        sim.ledger
            .release(0, IoBuf::from(earlier.encode().to_vec()));
        assert!(sim.ledger.conflicts().is_empty());
        sim.start_unwatched(0).await;
        context.sleep(Duration::from_secs(3)).await;
        let conflicts = sim.ledger.conflicts();
        assert!(
            conflicts
                .iter()
                .any(|c| c.signer == 0 && c.view == View::new(3) && c.rule == "notarize, notarize"),
            "the replayed notarize was not observed: {conflicts:?}"
        );
    });
}

/// A member killed while it certifies a block (its block store is slow) leaves nothing
/// running: the block is never written, no vote leaves after the kill, and the member
/// restarts cleanly on the same storage.
#[test]
fn restart_during_certification_leaves_no_stale_writes_or_votes() {
    const X: usize = 2;
    runner(0x5e12, Duration::from_secs(300)).start(|context| async move {
        let mut sim = Sim::new(context.child("sim"), Validators::equal(7), Home::healthy(3)).await;
        sim.certify_delay = Duration::from_millis(300);
        sim.start_all().await;
        sim.finalized(&[0, 1, 2, 3, 4, 5, 6], View::new(3)).await;
        while sim.ledger.unfinished_certifications(X).is_empty() {
            context.sleep(Duration::from_millis(5)).await;
        }
        let pending = sim.ledger.unfinished_certifications(X);
        let synced = sim.ledger.synced_blocks(X);
        sim.kill(X).await;
        let released = sim.ledger.released_by(X);
        let judged = sim.ledger.judged_by(X);

        context.sleep(Duration::from_secs(2)).await;
        assert_eq!(
            sim.ledger.synced_blocks(X),
            synced,
            "a block was stored after the kill"
        );
        let stored = context
            .scan(&format!("blocks-{X}"))
            .await
            .unwrap_or_default();
        for payload in &pending {
            assert!(
                !stored
                    .iter()
                    .any(|name| name.as_slice() == payload.as_ref()),
                "a block write outlived the kill"
            );
        }
        assert_eq!(
            sim.ledger.released_by(X),
            released,
            "a vote was sent after the kill"
        );
        assert_eq!(
            sim.ledger.judged_by(X),
            judged,
            "a vote was made after the kill"
        );

        sim.start(X).await;
        let others: Vec<usize> = (0..7).collect();
        let resume = sim.last_finalized(0);
        sim.finalized(&others, View::new(resume.get() + 10)).await;
        sim.check(&[]);
    });
}

/// Every certification a voter's application refuses is captured by view, and none before
/// (decision 0056: a refusal is a deadline miss even when no nullify vote shows it).
#[test]
fn refusals_are_captured() {
    let refusals = Refusals::default();
    let views = refusals.0.clone();
    let _capture = tracing::subscriber::set_default(refusals);
    runner(0x5e14, Duration::from_secs(120)).start(|context| async move {
        let mut sim = Sim::new(context.child("sim"), Validators::equal(4), Home::healthy(4)).await;
        for i in 0..4 {
            sim.start(i).await;
        }
        sim.finalized(&[0, 1, 2, 3], View::new(5)).await;
        assert!(views.lock().is_empty(), "no certification is refused yet");
        sim.refuse.from(View::new(40));
        sim.finalized(&[0, 1, 2, 3], View::new(39)).await;
        context.sleep(Duration::from_secs(5)).await;
        let refused = views.lock().clone();
        assert_eq!(refused.first(), Some(&40), "refused views: {refused:?}");
        assert!(refused.len() > 1, "refused views: {refused:?}");
        sim.refuse.lift();
        sim.check(&[]);
    });
}
