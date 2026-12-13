//! The pinned leader schedule (O-C6): CW's `RoundRobin` over the scheme's participants.

use commonware_consensus::simplex::elector::{
    Config as _, Elector as _, RoundRobin, RoundRobinElector,
};
use commonware_cryptography::Sha256;
use commonware_cryptography::certificate::Scheme as _;
use commonware_utils::ordered::Quorum as _;

use super::{committee, round, scheme};
use crate::leader::Schedule;
use crate::scheme::Scheme;

/// Each round's leader is the one CW's pinned elector picks among the consensus scheme's
/// participants, so validity and consensus name the same leader; with terms of one view,
/// every member leads once in n views.
#[test]
fn leader_follows_the_pinned_round_robin() {
    let weights = [3, 3, 3, 4];
    let schedule = Schedule::new(&committee(&weights));
    let participants = scheme(&weights, 0).participants().clone();
    let elector: RoundRobinElector<Scheme> = RoundRobin::<Sha256>::default().build(&participants);
    let mut led = Vec::new();
    for view in 1..=4 {
        let round = round(0, view);
        let leader = schedule.leader(round).unwrap();
        let expected = participants.key(elector.elect(round, ())).unwrap();
        assert_eq!(leader, expected, "view {view}");
        led.push(leader.clone());
    }
    led.sort();
    led.dedup();
    assert_eq!(led.len(), weights.len());
}
