//! A client's payments and proofs over the ingress network (network T1; storage P1–P5, Y6;
//! decision 0052), n = 4. Transfers come from the spare account, sent by client 1 to every
//! member (`Coded::submit`); proofs are asked by client 3.
//!
//! - `m1_replace_by_nonce` (T1, D-2):
//!   1. The spare account's first send carries its keys. A second payment sent before the first
//!      commits has no keys to be checked against and is dropped (decision 0039, D-1): the
//!      nonce stops at 1. Sent again once the first committed, it commits.
//!   2. A payment with tip 0, then, before it commits, its replacement at the same nonce with a
//!      tip of `TIP`. The replacement commits (BP2 offers the higher tip first at one nonce),
//!      and the original leaves every member's pool. Built in arrival order instead, the
//!      original commits.
//! - `m1_proof_round_trip` (P1–P5, Y6): once the first send commits, client 3 asks each member
//!   for the spare account's state proof and the first send's receipt proof. Each answer is a
//!   proof the wallet's verifier accepts, with a finalization from marshal that names its
//!   anchor, or `busy`; at least one member serves each. The finalization's signatures are the
//!   M2 wallet's to check (wallet-trust E2).

use std::time::Duration;

use commonware_p2p::{Receiver as _, Recipients, Sender as _};
use commonware_runtime::{Clock as _, Runner as _};
use kestrel_consensus::finalization::finalized_block;
use kestrel_execution::ledger::execute::View;
use kestrel_execution::state::Key;
use kestrel_protocol::header::Header;
use kestrel_wallet::frame::{self, AnchorRef, Answer, Outstanding, Query};

use crate::coded::ingress;
use crate::coded::run::Coded;
use crate::committee::Validators;
use crate::harness::runner;
use crate::load::Load;
use crate::meter::ms;
use crate::network::Home;

const N: usize = 4;
/// The replacement's tip: far above any transfer's fees, so the balance shows which committed.
const TIP: u64 = 1_000_000_000;
const POLL: Duration = Duration::from_millis(5);

/// Member `i`'s view of the spare account: its committed (nonce, balance).
async fn spare(sim: &Coded, i: usize) -> (u64, u64) {
    let store = sim.store(i).expect("the member runs");
    let shared = store.shared();
    let slot = shared.read().await;
    let store = slot.as_ref().expect("the member's store");
    let view = View {
        state: store.state(),
        parent: None,
    };
    let account = view
        .account(&sim.wallets.spare_address)
        .await
        .expect("the state")
        .expect("the spare account");
    (account.leaf.nonce, account.leaf.balance)
}

/// Member `i`'s committed nonce for the spare account.
pub async fn spare_nonce(sim: &Coded, i: usize) -> u64 {
    spare(sim, i).await.0
}

/// Polls member 0 until the spare account's nonce reaches `nonce`; returns the height of
/// member 0's tip then.
pub async fn until_spare_nonce(sim: &Coded, nonce: u64, within: Duration) -> u64 {
    let start = ms(sim.context.current());
    loop {
        if spare_nonce(sim, 0).await >= nonce {
            return sim.tip(0).expect("member 0 runs").height;
        }
        assert!(
            ms(sim.context.current()) - start < within.as_millis() as u64,
            "the spare account's nonce did not reach {nonce} within {within:?}"
        );
        sim.context.sleep(POLL).await;
    }
}

/// A state request with `id` for the spare account, naming no anchor.
pub fn state_request(sim: &Coded, id: u32) -> Vec<u8> {
    request(sim, id, query_state(sim)).encode()
}

fn query_state(sim: &Coded) -> Query {
    Query::State {
        account: Key::new(*sim.wallets.spare_address.hash()),
    }
}

fn request(_sim: &Coded, id: u32, query: Query) -> frame::Request {
    frame::Request {
        id,
        held: frame::Digest::from([0; 32]),
        query,
    }
}

fn run(seed: u64, body: impl AsyncFnOnce(&mut Coded)) {
    runner(seed, Duration::from_secs(180)).start(|context| async move {
        let load = Load {
            spare: true,
            ..Load::IDLE
        };
        let mut sim = Coded::new(context, Validators::equal(N), Home::healthy(seed), load).await;
        sim.start_all().await;
        sim.context.sleep(Duration::from_secs(3)).await;
        let from = ms(sim.context.current());
        sim.meter.open(sim.context.current());
        body(&mut sim).await;
        let report = sim.finish(from, Duration::from_secs(2)).await;
        assert!(report.complete(), "{report}");
    });
}

/// T1's client rule and D-2's order, end to end over the ingress network.
#[test]
fn m1_replace_by_nonce() {
    run(0x7e, async |sim| {
        // 1. One at a time until the keys commit.
        let first = sim.spare_transfer(0, true);
        let early = sim.spare_transfer(1, false);
        sim.submit(&first).await;
        sim.submit(&early).await;
        until_spare_nonce(sim, 1, Duration::from_secs(10)).await;
        sim.context.sleep(Duration::from_secs(2)).await;
        assert_eq!(
            spare_nonce(sim, 0).await,
            1,
            "a payment sent before the keys committed"
        );
        let again = sim.spare_transfer(1, false);
        sim.submit(&again).await;
        until_spare_nonce(sim, 2, Duration::from_secs(10)).await;

        // 2. A replacement at the same nonce, with a higher tip.
        let (_, before) = spare(sim, 0).await;
        let original = sim.spare_transfer_tipped(2, false, 0);
        let replacement = sim.spare_transfer_tipped(2, false, TIP);
        assert_ne!(original.id(), replacement.id());
        sim.submit(&original).await;
        sim.submit(&replacement).await;
        // The original was really pooled, so the cleanup check below is not vacuous: watched
        // every millisecond from the send until the nonce moves.
        let mut pooled_somewhere = false;
        while !pooled_somewhere && spare_nonce(sim, 0).await < 3 {
            for node in sim.nodes.iter().flatten() {
                let pooled = node.target.admission.lock().await.candidates();
                pooled_somewhere |= pooled.iter().any(|tx| tx.id() == original.id());
            }
            sim.context.sleep(Duration::from_millis(1)).await;
        }
        until_spare_nonce(sim, 3, Duration::from_secs(10)).await;
        let (_, after) = spare(sim, 0).await;
        let paid = before - after;
        println!("m1_replace_by_nonce: nonce 2 cost the sender {paid}");
        assert!(
            paid > TIP,
            "the original committed, not its replacement ({paid} paid)"
        );
        assert!(pooled_somewhere, "the original was never pooled");
        sim.context.sleep(Duration::from_millis(500)).await;
        for (i, node) in sim.nodes.iter().enumerate() {
            let node = node.as_ref().expect("every member runs");
            let pooled = node.target.admission.lock().await.candidates();
            assert!(
                pooled.iter().all(|tx| tx.id() != original.id()),
                "member {i} still pools the replaced payment"
            );
        }
    });
}

/// P1–P5 and Y6 against real marshal evidence, over the ingress network.
#[test]
fn m1_proof_round_trip() {
    run(0x9f, async |sim| {
        let first = sim.spare_transfer(0, true);
        sim.submit(&first).await;
        let height = until_spare_nonce(sim, 1, Duration::from_secs(10)).await;
        // Member 0 saw the nonce move within 5 ms of the commit, so `height` is the block that
        // holds the first send: its only transaction, so receipt 0 (the receipt names it).
        sim.context.sleep(Duration::from_secs(1)).await;
        let mut client = ingress::register(&sim.ingress, &ingress::clients()[3]).await;
        let mut wallet = Outstanding::default();
        let (mut state_served, mut receipt_served, mut busy) = (0, 0, 0);
        let members = sim.validators.keys.clone();
        let mut id = 0;
        for member in &members {
            for query in [query_state(sim), Query::Receipt { height, index: 0 }] {
                id += 1;
                let sent = request(sim, id, query);
                let bytes = wallet.send(member.clone(), sent).expect("a fresh id");
                let _ = client
                    .proofs
                    .0
                    .send(Recipients::One(member.clone()), bytes, false);
                let (from, reply) = client.proofs.1.recv().await.expect("an answer");
                match wallet.receive(&from, reply.as_ref()) {
                    frame::Received::Answered(_, Ok(Answer::State { proof, anchor })) => {
                        let AnchorRef::Sent(bundle) = anchor else {
                            unreachable!("the request named no anchor")
                        };
                        let header = Header::decode(&bundle.header).expect("the anchor");
                        assert_eq!(finalized_block(&bundle.finalization), Some(header.digest));
                        let account = Key::new(*sim.wallets.spare_address.hash());
                        let value = proof.verify(&header.state_root, &account).expect("valid");
                        assert!(value.is_some(), "the spare account is absent");
                        state_served += 1;
                    }
                    frame::Received::Answered(_, Ok(Answer::Receipt { proof, anchor })) => {
                        let AnchorRef::Sent(bundle) = anchor else {
                            unreachable!("the request named no anchor")
                        };
                        let header = Header::decode(&bundle.header).expect("the anchor");
                        assert_eq!(finalized_block(&bundle.finalization), Some(header.digest));
                        let verified = proof.verify(&header, height, 0).expect("a valid proof");
                        // `version ‖ tx_id ‖ …` (wallet-trust, Receipt).
                        let tx_id = verified.receipt.get(1..33);
                        assert_eq!(tx_id, Some(&first.id()[..]), "receipt 0 names another tx");
                        receipt_served += 1;
                    }
                    frame::Received::Answered(_, Ok(Answer::Busy)) => busy += 1,
                    other => unreachable!("member {from:?}: {other:?}"),
                }
                sim.context.sleep(Duration::from_millis(100)).await;
            }
        }
        println!(
            "m1_proof_round_trip: state {state_served}, receipt {receipt_served}, busy {busy} \
             of {} members",
            members.len()
        );
        assert!(
            state_served > 0 && receipt_served > 0,
            "no member served a proof"
        );
    });
}
