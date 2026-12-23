use super::*;

/// A funding sent again at the same nonce funds the same account: the first copy may commit.
#[test]
fn a_funding_sent_again_keeps_its_account() {
    let (mut funded, mut next) = (Funded::new(), 100);
    assert_eq!(fund(&mut funded, &mut next, 3, 7), 100);
    assert_eq!(fund(&mut funded, &mut next, 4, 7), 101);
    assert_eq!(fund(&mut funded, &mut next, 3, 7), 100);
    assert_eq!(funded, [(3, 7, 100), (4, 7, 101)]);
}

/// A funder that never commits holds up only its own accounts.
#[test]
fn a_stuck_funder_blocks_no_other() {
    let mut funded = Funded::from([(0, 0, 10), (1, 0, 11), (1, 1, 12)]);
    let committed = |i: usize| [0, 1][i];
    assert_eq!(ready(&mut funded, committed), Some(11));
    assert_eq!(ready(&mut funded, committed), None);
    assert_eq!(funded, [(0, 0, 10), (1, 1, 12)]);
}

/// An account with transfers always in flight sends none again while they commit, and all
/// again once none has committed for `STALE`.
#[test]
fn only_an_account_that_stopped_committing_sends_again() {
    let stale = STALE.as_millis() as u64;
    let mut sending = Sending::default();
    for committed in 0..100 {
        sending.update(committed, committed * 1_000);
        assert_eq!(sending.next, if committed == 0 { 0 } else { committed + 1 });
        sending.next = committed + 2;
    }
    sending.update(99, 99_000 + stale);
    assert_eq!(sending.next, 101);
    sending.update(99, 99_001 + stale);
    assert_eq!(sending.next, 99);
}
