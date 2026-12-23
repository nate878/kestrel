use std::collections::VecDeque;

use super::{create_new, fund};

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
