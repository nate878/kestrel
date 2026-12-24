use std::collections::VecDeque;

use super::{ACCOUNTS, WINDOW, create_new, fund, ready};

/// A funding sent again at the same nonce funds the same account: the first copy may commit.
#[test]
fn a_funding_sent_again_keeps_its_account() {
    let (mut funded, mut next) = (VecDeque::new(), 100);
    assert_eq!(fund(&mut funded, &mut next, 3, 7), 100);
    assert_eq!(fund(&mut funded, &mut next, 3, 8), 101);
    assert_eq!(fund(&mut funded, &mut next, 4, 7), 102);
    assert_eq!(fund(&mut funded, &mut next, 3, 7), 100);
    assert_eq!(funded, [(3, 7, 100), (3, 8, 101), (4, 7, 102)]);
}

/// One funder that never commits holds up no other's accounts, and the queue stays bounded.
#[test]
fn a_stuck_funder_blocks_no_other() {
    let (mut funded, mut next) = (VecDeque::new(), 0);
    let mut committed = vec![0; ACCOUNTS as usize];
    let mut first_sends = 0;
    for _ in 0..1_000 {
        // As `Load::next`: a ready account first, else a funding from each sender's window.
        while ready(&mut funded, |i| Some(committed[i])).is_some() {
            first_sends += 1;
        }
        for (i, committed) in committed.iter().enumerate() {
            for nonce in *committed..committed + WINDOW {
                fund(&mut funded, &mut next, i, nonce);
            }
        }
        assert!(funded.len() as u64 <= WINDOW * u64::from(ACCOUNTS));
        // All but sender 0 commit.
        committed.iter_mut().skip(1).for_each(|c| *c += 1);
    }
    assert_eq!(first_sends, 999 * u64::from(ACCOUNTS - 1));
}

#[test]
fn send_times_never_replace_a_file() {
    let path = std::env::temp_dir().join(format!("kestrel-load-times-{}", std::process::id()));
    std::fs::write(&path, b"kept").unwrap();
    let refused = create_new(&path).is_err();
    let left = std::fs::read(&path).unwrap();
    std::fs::remove_file(&path).unwrap();
    assert!(refused);
    assert_eq!(left, b"kept");
}
