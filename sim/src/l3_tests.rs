//! The trace reader's credit and exit rules (consensus spec "L3 recovery checks").

use super::*;

fn stalled(view: u64) -> Event {
    Event::Stalled { signer: 0, view }
}

fn counted(reply: u64, stalled: u64) -> Event {
    Event::Counted {
        signer: 0,
        reply,
        stalled,
        kind: "finalization",
    }
}

fn moved(from: u64, to: u64, reply: Option<u64>) -> Event {
    Event::Moved {
        signer: 0,
        from,
        to,
        reply,
    }
}

#[test]
fn credits_the_reply_that_moved_the_voter() {
    let events = [stalled(5), counted(1, 5), moved(5, 8, Some(1))];
    let exit = exit(&events, 0, View::new(5));
    assert_eq!(exit.left, Some((View::new(5), View::new(8))));
    assert_eq!(exit.credited, Some(Kind::Finalization));
}

/// The same certificate delivered as a counted reply after the voter already left by another
/// path earns no credit, though its bytes equal the certificate the voter left by.
#[test]
fn no_credit_for_a_reply_after_the_voter_left() {
    let events = [
        stalled(5),
        moved(5, 6, None),
        counted(1, 5),
        moved(6, 9, Some(1)),
    ];
    let exit = exit(&events, 0, View::new(5));
    assert_eq!(exit.left, Some((View::new(5), View::new(6))));
    assert_eq!(exit.credited, None);
}

/// Across a restart: the replayed journal moves the new incarnation past the stalled view, and
/// a reply counted before the restart earns no credit, even were it carried over.
#[test]
fn no_credit_across_a_restart() {
    let replayed = [
        stalled(5),
        counted(1, 5),
        Event::Started { signer: 0 },
        moved(0, 1, None),
        moved(1, 6, None),
    ];
    assert_eq!(exit(&replayed, 0, View::new(5)).credited, None);
    let carried = [
        stalled(5),
        counted(1, 5),
        Event::Started { signer: 0 },
        moved(4, 6, Some(1)),
    ];
    let exit = exit(&carried, 0, View::new(5));
    assert!(exit.left.is_some());
    assert_eq!(exit.credited, None);
}

/// A view exit counts as leaving even if no vote follows it before the deadline.
#[test]
fn an_exit_without_a_later_vote_is_an_exit() {
    let events = [stalled(5), moved(5, 6, None)];
    assert_eq!(
        exit(&events, 0, View::new(5)).left,
        Some((View::new(5), View::new(6)))
    );
    assert_eq!(exit(&[stalled(5)], 0, View::new(5)).left, None);
}

/// Transitions before the stall, and other signers', are not exits from it.
#[test]
fn exits_are_after_the_stall_and_by_the_signer() {
    let events = [
        moved(4, 6, None),
        stalled(5),
        Event::Moved {
            signer: 1,
            from: 5,
            to: 6,
            reply: None,
        },
    ];
    assert_eq!(exit(&events, 0, View::new(5)).left, None);
}
