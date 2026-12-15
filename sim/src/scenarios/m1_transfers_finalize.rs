//! Transfers finalize on the real node (execution BV1, BP2, D1; network T1; PR 6 requirement 7).
//! n = 7 under the loaded run's 300 transfers a second, each sent by a client to every member
//! over the ingress network (decision 0052).
//! The spare account sends its first transfer, carrying its keys, then its nonces 3, 2 and 1 in
//! that order to every member at once.
//!
//! Bar: the three commit together, in one block, in nonce order: the leader builds from T5's
//! pool (`Admission::candidates`) in BP2's order, each sender's nonces in turn. Built in arrival
//! order instead, nonces 3 and 2 fail V on the running state and only nonce 1 goes in. The
//! loaded blocks finalize, and every member publishes the same headers, roots included (D1),
//! and passes the run's checks.

use std::time::Duration;

use commonware_runtime::{Clock as _, Runner as _};
use kestrel_execution::ledger::execute::View;

use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 7;
const WAIT: Duration = Duration::from_secs(10);
const POLL: Duration = Duration::from_millis(5);

/// Member 0's committed height and the spare account's committed nonce.
async fn sample(sim: &Coded) -> (u64, u64) {
    let store = sim.store(0).expect("member 0 runs");
    let shared = store.shared();
    let slot = shared.read().await;
    let store = slot.as_ref().expect("member 0's store");
    let view = View {
        state: store.state(),
        parent: None,
    };
    let account = view
        .account(&sim.wallets.spare_address)
        .await
        .expect("the state")
        .expect("the spare account");
    (store.published().tip().header.height, account.leaf.nonce)
}

/// Polls member 0 until the spare account's nonce reaches `nonce`; returns each change seen as
/// (height, nonce).
async fn until_nonce(sim: &Coded, nonce: u64) -> Vec<(u64, u64)> {
    let start = ms(sim.context.current());
    let mut seen: Vec<(u64, u64)> = Vec::new();
    loop {
        let (height, now) = sample(sim).await;
        if seen.last().is_none_or(|&(_, n)| n != now) {
            seen.push((height, now));
        }
        if now >= nonce {
            return seen;
        }
        assert!(
            ms(sim.context.current()) - start < WAIT.as_millis() as u64,
            "the spare account's nonce did not reach {nonce} within {WAIT:?}: {seen:?}"
        );
        sim.context.sleep(POLL).await;
    }
}

fn transfers_finalize(seed: u64) {
    runner(seed, Duration::from_secs(300)).start(|context| async move {
        let load = Load {
            spare: true,
            ..Load::LOADED
        };
        let mut sim = Coded::new(context, Validators::equal(N), Home::healthy(seed), load).await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(5)).await;
        let from = ms(sim.context.current());
        sim.meter.open(sim.context.current());

        // The first send carries the account's keys, one at a time (decision 0039, D-1).
        let first = sim.spare_transfer(0, true);
        sim.submit(&first).await;
        until_nonce(&sim, 1).await;

        // Nonces 3, 2, 1, out of order, to every member at once.
        let later: Vec<_> = [3, 2, 1].map(|n| sim.spare_transfer(n, false)).into();
        for tx in &later {
            sim.submit(tx).await;
        }
        let seen = until_nonce(&sim, 4).await;
        assert_eq!(
            seen.iter().map(|&(_, n)| n).collect::<Vec<_>>(),
            [1, 4],
            "nonces 1 to 3 did not commit in one block, (height, nonce): {seen:?}"
        );

        sim.context.sleep(Duration::from_secs(5)).await;
        let report = sim.finish(from, Duration::from_secs(5)).await;
        println!("m1_transfers_finalize: (height, nonce) {seen:?}\n{report}");
        assert!(report.payments > 0, "no loaded block finalized");
        assert!(report.complete(), "{report}");
        sim.agreed_tips().await;
    });
}

/// One sender's nonces, sent out of order, are built into one block in nonce order, under load.
#[test]
fn m1_transfers_finalize() {
    transfers_finalize(0x7f);
}
