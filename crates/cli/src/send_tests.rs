use super::*;
use crate::output::{UNIT, tests::ACCOUNT_0};

fn words(s: &str) -> Vec<String> {
    s.split(' ').map(str::to_owned).collect()
}

/// Plan Review Focus 5: a mistyped or Bech32 (not Bech32m) address is refused before any
/// connection (`run` parses it first), naming the failed check.
#[test]
fn send_refuses_bad_address_offline() {
    for (bad, check) in [
        (
            "k1q7sl3gcsrpcyle0t66q00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p3",
            "address checksum",
        ),
        (
            "k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqwlrjyn",
            "address checksum",
        ),
        (
            "k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p",
            "address length",
        ),
    ] {
        let e = parse_address(&words(bad)).unwrap_err();
        assert!(e.text.contains(check), "{bad}: {}", e.text);
        assert!(e.text.ends_with("nothing was sent."), "{}", e.text);
    }
}

#[test]
fn send_accepts_grouped_address() {
    let grouped = "k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3";
    let expected = Address::decode(ACCOUNT_0).unwrap();
    // Typed unquoted (one argument per group) or quoted (one argument with spaces).
    assert_eq!(parse_address(&words(grouped)).unwrap(), expected);
    assert_eq!(parse_address(&[grouped.to_owned()]).unwrap(), expected);
    assert_eq!(parse_address(&[ACCOUNT_0.to_owned()]).unwrap(), expected);
}

#[test]
fn send_confirms_full_address_and_fee() {
    let to = Address::decode(ACCOUNT_0).unwrap();
    assert_eq!(
        confirmation(crate::ui::Plain, &to, 5 * UNIT, 2_762_000, 60),
        format!(
            "  ── Send {}\n\n  \
             To      k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6\n          \
             lt7h xgrh aed6 y3rq j7mz unqm rn7p 3\n  \
             Amount  5.00 KSTL\n  \
             Fee     0.002762 KSTL\n",
            "─".repeat(50)
        )
    );
}

/// H3 and P3: without a receipt, an advanced nonce is never shown as verified.
#[test]
fn nonce_advanced_unconfirmed() {
    let mut id = [0u8; 32];
    id[..2].copy_from_slice(&[0x3f, 0x9a]);
    assert_eq!(
        unconfirmed(&id, true),
        "Nonce advanced; payment unconfirmed"
    );
    assert_eq!(
        unconfirmed(&id, false),
        "Sent but not yet verified (tx 3f9a…). Check kestrel balance before sending again."
    );
}
