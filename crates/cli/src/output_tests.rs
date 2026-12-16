use super::*;

/// The crypto spec's test-phrase account 0 (`vectors/addresses.json`).
pub const ACCOUNT_0: &str = "k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p3";

#[test]
fn receive_groups_of_four() {
    assert_eq!(
        group(ACCOUNT_0),
        "k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3"
    );
}

#[test]
fn amounts_align_on_the_decimal_point() {
    assert_eq!(
        amounts(&[5 * UNIT, 2_762_000]),
        ["5.00 KSTL", "0.002762 KSTL"]
    );
    assert_eq!(
        amounts(&[1_000 * UNIT, 5 * UNIT]),
        ["1,000.00 KSTL", "    5.00 KSTL"]
    );
    assert_eq!(
        amounts(&[12 * UNIT + UNIT / 2, 3 * UNIT / 1000]),
        ["12.50 KSTL", " 0.003 KSTL"]
    );
    assert_eq!(amount(1), "0.000000001 KSTL");
    assert_eq!(amount(0), "0.00 KSTL");
}

#[test]
fn amounts_parse_exactly() {
    assert_eq!(parse_amount("5"), Ok(5 * UNIT));
    assert_eq!(parse_amount("0.25"), Ok(UNIT / 4));
    assert_eq!(parse_amount(".5"), Ok(UNIT / 2));
    assert_eq!(parse_amount("1,000"), Ok(1_000 * UNIT));
    assert_eq!(parse_amount("0.000000001"), Ok(1));
    for bad in [
        "",
        ".",
        "-1",
        "1e9",
        "five",
        "0",
        "0.0000000001",
        "18446744074",
    ] {
        assert!(parse_amount(bad).is_err(), "{bad}");
    }
}

#[test]
fn stale_old_header() {
    let now = 10_000_000;
    assert_eq!(stale_mark(now - 60_000, now), None);
    assert_eq!(
        stale_mark(now - 4 * 60_000, now).as_deref(),
        Some(
            "(stale: newest verified block is 4 min old; the chain may be halted or nodes behind)"
        )
    );
}

#[test]
fn stale_clock_behind() {
    let now = 10_000_000;
    assert_eq!(stale_mark(now + 60_000, now), None);
    assert_eq!(
        stale_mark(now + 3 * 60_000, now).as_deref(),
        Some("(stale: your clock is 3 min behind the chain; check the system time)")
    );
}

#[test]
fn utc_dates() {
    assert_eq!(utc(0), "1970-01-01 00:00 UTC");
    // 2026-12-15 14:02:11 UTC.
    assert_eq!(utc(1_797_343_331_000), "2026-12-15 14:02 UTC");
}

/// X1e: each text stream's first text is the header, `◆ Kestrel · DEVNET` in a devnet build,
/// then a blank line; once per stream.
#[test]
fn devnet_outputs_labelled() {
    // Captured by the test harness, neither stream is a terminal: no colour.
    let title = if devnet() {
        "Kestrel · DEVNET"
    } else {
        "Kestrel"
    };
    assert_eq!(Stream::Out.label(), format!("  ◆ {title}\n\n"));
    assert_eq!(Stream::Out.label(), "");
    assert_eq!(Stream::Err.label(), format!("  ◆ {title}\n\n"));
}

/// X1e with `--json`, unchanged: a devnet build's JSON carries the network, and each stream's
/// first text the bare `DEVNET` line; any other build carries neither.
#[test]
fn devnet_json_labelled() {
    set_json(true);
    let value = json(serde_json::json!({ "balance": 1 }));
    if devnet() {
        assert_eq!(value, r#"{"balance":1,"network":"DEVNET"}"#);
        assert_eq!(Stream::Out.label(), "DEVNET\n");
        assert_eq!(Stream::Out.label(), "");
        assert_eq!(Stream::Err.label(), "DEVNET\n");
    } else {
        assert_eq!(value, r#"{"balance":1}"#);
        assert_eq!(Stream::Out.label(), "");
    }
}
