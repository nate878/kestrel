//! How the home screen and `status` look (`crates/cli/README.md`, output style).

use comfy_table::{CellAlignment, Table, presets};
use serde_json::json;

use super::{Home, Survey};
use crate::output::{self, Stream, amount};
use crate::session::State;
use crate::ui::{self, Ink, Style, paint};

/// The home screen's menu: each group of `help`'s, with the commands a person runs most.
pub const MENU: &[(&str, &str)] = &[
    ("Wallet", "send · receive · balance · history"),
    #[cfg(feature = "devnet")]
    ("Network", "status · faucet · devnet init"),
    #[cfg(not(feature = "devnet"))]
    ("Network", "status · devnet init"),
    ("Node", "node start · node check"),
];

fn age(state: &State) -> String {
    let (now, at) = (output::now_ms(), state.anchor.header.timestamp_ms);
    if at > now {
        format!("{} ahead", output::span(at - now))
    } else {
        format!("{} ago", output::span(now - at))
    }
}

pub fn print_status(json: bool, survey: &Survey) {
    if json {
        let nodes: Vec<_> = survey
            .rows
            .iter()
            .map(|r| match &r.result {
                Ok(s) => json!({
                    "node": r.node, "address": r.address, "verified": true,
                    "height": s.anchor.header.height, "time_ms": s.anchor.header.timestamp_ms,
                }),
                Err(why) => json!({
                    "node": r.node, "address": r.address, "verified": false, "error": why,
                }),
            })
            .collect();
        output::out(&output::json(json!({
            "nodes": nodes,
            "answered": survey.answered(),
            "height": survey.newest_state().map(|s| s.anchor.header.height),
            "stale": survey.stale,
        })));
    } else {
        output::out(&status_text(survey, Ink::of(Stream::Out)));
    }
}

pub fn status_text(survey: &Survey, ink: Ink) -> String {
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED.with_rounded_corners())
        .set_header(vec!["Node", "Address", "Height", "Last block", "State"]);
    for row in &survey.rows {
        let (height, last, state) = match &row.result {
            Ok(s) => (
                output::thousands(s.anchor.header.height),
                age(s),
                "✔ verified".to_string(),
            ),
            Err(why) => ("—".into(), "—".into(), format!("✗ {why}")),
        };
        table.add_row(vec![
            row.node.to_string(),
            row.address.clone(),
            height,
            last,
            state,
        ]);
    }
    if let Some(column) = table.column_mut(2) {
        column.set_cell_alignment(CellAlignment::Right);
    }
    let mut summary = format!("{}/{} nodes verified", survey.answered(), survey.rows.len());
    if let Some(s) = survey.newest_state() {
        summary.push_str(&format!(
            " · block {} · {}",
            output::thousands(s.anchor.header.height),
            age(s)
        ));
    }
    let indented: Vec<String> = table.lines().map(|l| format!("  {l}")).collect();
    let mut out = format!(
        "{}\n\n{}\n\n  {}",
        ui::rule(ink, "Status", ui::width()),
        indented.join("\n"),
        paint(ink, Style::Dim, &summary)
    );
    if let Some(mark) = &survey.stale {
        out.push_str(&format!(
            "\n{}",
            ui::warn(ink, mark.trim_matches(['(', ')']))
        ));
    }
    out
}

pub fn print_home(json: bool, home: &Home) {
    if json {
        output::out(&output::json(json!({
            "address": home.address.map(|a| a.encode()),
            "balance": home.balance,
            "height": home.height,
            "answered": home.answered,
            "nodes": home.nodes,
            "note": home.note,
        })));
        return;
    }
    let ink = Ink::of(Stream::Out);
    // The title line carries the chain (X1e's label first, then the chain).
    let title = if Stream::Out.claim_label() {
        format!(
            "{}\n\n",
            ui::title(
                ink,
                &format!("{} · {}", output::title_text(), chain_line(home))
            )
        )
    } else {
        String::new()
    };
    let _ = Stream::Out.write(&format!("{title}{}\n", home_text(home, ink, ui::width())));
}

/// The title line's chain part: `block 131,825 · 4/4 nodes`.
pub fn chain_line(home: &Home) -> String {
    match home.height {
        Some(h) => format!(
            "block {} · {}/{} nodes",
            output::thousands(h),
            home.answered,
            home.nodes
        ),
        None if home.nodes > 0 => format!("offline · 0/{} nodes", home.nodes),
        None => "no chain".into(),
    }
}

/// The home screen below its title line.
pub fn home_text(home: &Home, ink: Ink, width: usize) -> String {
    const LABEL: usize = 8;
    let mut lines = vec![
        match home.balance {
            Some(units) => ui::field("Balance", LABEL, &paint(ink, Style::Bold, &amount(units))),
            None => ui::field("Balance", LABEL, &paint(ink, Style::Dim, "—")),
        },
        match &home.address {
            Some(a) => ui::field_address("Address", LABEL, &a.encode(), width),
            None => ui::field(
                "Address",
                LABEL,
                &paint(ink, Style::Dim, "kestrel wallet create"),
            ),
        },
        String::new(),
    ];
    for (group, items) in MENU {
        lines.push(ui::field(group, LABEL, &paint(ink, Style::Dim, items)));
    }
    lines.push(String::new());
    if let Some(note) = &home.note {
        lines.push(ui::note(ink, note, width));
    }
    lines.push(format!(
        "  {}",
        paint(ink, Style::Dim, "kestrel help shows every command.")
    ));
    lines.join("\n")
}
