use super::*;

const ADDRESS: &str = "k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p3";

#[test]
fn rule_spans_the_width() {
    let line = rule(Plain, "Send", 40);
    assert_eq!(line, format!("  ── Send {}", "─".repeat(30)));
    assert_eq!(line.chars().count(), 40);
}

#[test]
fn prose_wraps_at_the_width_with_the_margin() {
    let text = wrap(
        "Write down these 24 words, in order. They are shown only now.",
        2,
        30,
    );
    assert_eq!(
        text,
        "  Write down these 24 words,\n  in order. They are shown\n  only now."
    );
    assert!(text.lines().all(|l| l.chars().count() <= 30));
}

/// Groups of four; two aligned lines in the 60-column layout, four on a narrow terminal.
#[test]
fn address_wraps_onto_aligned_lines() {
    assert_eq!(
        field_address("To", 6, ADDRESS, 60),
        "  To      k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6\n          lt7h xgrh aed6 y3rq j7mz unqm rn7p 3"
    );
    let narrow = field_address("To", 6, ADDRESS, 30);
    assert_eq!(narrow.lines().count(), 4);
    assert!(narrow.lines().all(|l| l.chars().count() <= 30), "{narrow}");
    assert!(
        narrow
            .lines()
            .skip(1)
            .all(|l| l.starts_with(&" ".repeat(10)))
    );
}

/// The 24 words in a numbered four-column grid, aligned, written straight to the terminal.
#[test]
fn words_in_an_aligned_grid() {
    let words: Vec<String> = (1..=24).map(|i| format!("w{i}")).collect();
    let mut out = Vec::new();
    write_words(
        &mut out,
        &words.iter().map(String::as_str).collect::<Vec<_>>(),
    )
    .unwrap();
    let grid = String::from_utf8(out).unwrap();
    let rows: Vec<&str> = grid.lines().collect();
    assert_eq!(rows.len(), 6);
    assert_eq!(rows[0], "   1 w1          2 w2          3 w3          4 w4");
    assert_eq!(
        rows[5],
        "  21 w21        22 w22        23 w23        24 w24"
    );
    assert!(rows.iter().all(|r| r.chars().count() <= 60));
}

/// An error: "✗" and what happened, then one line of what to do.
#[test]
fn error_is_a_cross_and_what_to_do() {
    assert_eq!(
        error(
            Plain,
            "That is not a valid address (checksum). Check it and try again; nothing was sent.",
            60
        ),
        "  ✗ That is not a valid address (checksum).\n    Check it and try again; nothing was sent."
    );
    assert_eq!(
        error(Plain, "Wrong passphrase.", 60),
        "  ✗ Wrong passphrase."
    );
}

#[test]
fn marks_and_prompts() {
    assert_eq!(ok(Plain, "Wallet created"), "  ✔ Wallet created");
    assert_eq!(warn(Plain, "Stale"), "  ! Stale");
    assert_eq!(prompt_at("Send? [y/n] ", 60), "  ? Send? [y/n] ");
    assert_eq!(
        prompt_at(
            "Add a separate recovery phrase? It takes the account back. [y/n] ",
            40
        ),
        "  ? Add a separate recovery phrase? It\n    takes the account back. [y/n] "
    );
    assert_eq!(
        paint(Styled, Style::Ok, "✔"),
        "\x1b[32m✔\x1b[0m",
        "colour only when the stream takes it"
    );
}
