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
    assert!(lines[0].starts_with("  ── History ─"), "{text}");
    // A bordered table: header, then one row per payment, aligned.
    assert!(lines[2].starts_with("  ╭"), "{text}");
    assert!(
        lines[3].contains("Payment") && lines[3].contains("Fee"),
        "{text}"
    );
    let sent = lines
        .iter()
        .find(|l| l.contains("✔ Sent"))
        .expect("the sent row");
    assert!(
        sent.contains("5.00 KSTL") && sent.contains("0.002762 KSTL"),
        "{sent}"
    );
    assert!(sent.contains("1970-01-01 00:00"), "{sent}");
    assert!(lines.iter().any(|l| l.contains("✗ Failed 3")), "{text}");
    // Each address in full, in groups of four, under its number.
    let to = to.encode();
    assert!(
        text.contains(&format!("  1 To  {}", crate::output::group(&to[..32]))),
        "{text}"
    );
    assert!(text.contains(&crate::output::group(&to[32..])), "{text}");
    assert!(
        text.ends_with(
            "  Payments others sent to this wallet are not listed yet;\n  your balance includes them."
        ),
        "{text}"
    );
    assert!(history_text(&[], &me, Stream::Out).contains("\n  No payments sent"));
}

/// H2: "Sent ✔" and "Received ✔" only for a transfer this account sent or received; any other
/// receipt is shown as what it is.
#[test]
fn failed_or_non_transfer_receipt_not_received() {
    let me = Address::from_hash([1; 32]);
    let other = Address::from_hash([2; 32]);
    let fields = |tx_type, sender: &Address, recipient: &Address| Fields {
        tx_id: [9; 32],
        status: 0,
        tx_type,
        sender: *sender.hash(),
        sender_nonce: 0,
        fee_paid: 1,
        recipient: *recipient.hash(),
        amount: 1,
        reference: 0,
    };
    let transfer = kestrel_protocol::tx::TRANSFER;
    assert_eq!(direction(&fields(transfer, &me, &other), &me), "sent");
    assert_eq!(direction(&fields(transfer, &other, &me), &me), "received");
    assert_eq!(direction(&fields(transfer, &other, &other), &me), "other");
    assert_eq!(direction(&fields(7, &me, &other), &me), "other");
    let entry = Entry {
        fields: fields(7, &me, &other),
        height: 1,
        time_ms: 0,
    };
    let text = history_text(&[entry], &me, Stream::Out);
    assert!(text.contains("! Type 7"), "{text}");
    assert!(!text.contains('✔'), "{text}");
}
