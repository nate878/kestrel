use super::*;
use crate::output::UNIT;
use crate::session::Failure;

fn failure(node: &str, why: &str, bad_data: bool) -> Failure {
    Failure {
        node: node.into(),
        why: why.into(),
        bad_data,
    }
}

/// P1: when every node fails, one line names the last failed check, exit status 2.
#[test]
fn all_nodes_fail_screen() {
    let stop = Stop::AllFailed(vec![
        failure("node 0", "invalid state proof", true),
        failure("node 1", "did not answer", false),
        failure("node 2", "invalid finality certificate", true),
    ]);
    assert_eq!(
        stop_text(&stop),
        "Could not verify: every node sent data that failed verification (last: node 2, invalid finality certificate)."
    );
    assert_eq!(Failed::from(stop).code, 2);
    let silent = Stop::AllFailed(vec![failure("node 3", "did not answer", false)]);
    assert_eq!(
        stop_text(&silent),
        "Could not reach the devnet: no node answered (last: node 3, did not answer). Is it running? Start it with scripts/devnet.sh, then try again."
    );
}

/// H4: each entry is labelled by its receipt; the list never claims to be complete.
#[test]
fn history_labels() {
    let me = Address::from_hash([1; 32]);
    let to = Address::from_hash([2; 32]);
    let entry = |status| Entry {
        fields: Fields {
            tx_id: [9; 32],
            status,
            tx_type: kestrel_protocol::tx::TRANSFER,
            sender: *me.hash(),
            sender_nonce: 0,
            fee_paid: 2_762_000,
            recipient: *to.hash(),
            amount: 5 * UNIT,
            reference: 0,
        },
        height: 7,
        time_ms: 0,
    };
    let text = history_text(&[entry(0), entry(3)], &me, Stream::Out);
    let lines: Vec<&str> = text.lines().collect();
    assert_eq!(
        lines[0],
        "1970-01-01 00:00 UTC  Sent ✓      5.000000 KSTL   fee 0.002762 KSTL"
    );
    assert_eq!(lines[1], format!("  to {}", group(&to.encode())));
    assert!(lines[2].contains("Failed ( 3)"), "{}", lines[2]);
    assert_eq!(
        lines.last(),
        Some(&"Payments to this wallet are not listed yet; your balance includes them.")
    );
    assert!(history_text(&[], &me, Stream::Out).starts_with("No payments sent"));
}
