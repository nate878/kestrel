//! The home screen (bare `kestrel`) and `kestrel status` (owner, 2026-12-16; plan P-4). Both ask
//! each node the existing state query (S1) and show only what verified: no new query kind.
//! "Nodes" counts the nodes whose state verified; a block's age is the newest verified
//! header's time (its proposer's clock) against this computer's.

use std::time::{Duration, Instant};

use comfy_table::{CellAlignment, Table, presets};
use commonware_runtime::Supervisor as _;
use kestrel_crypto::address::Address;
use kestrel_wallet::store::Change;
use serde_json::json;

use crate::account::{self, Failed};
use crate::chain::{self, Chain};
use crate::output::{self, Stream, amount};
use crate::session::{Session, State};
use crate::ui::{self, Ink, Style, paint};
use crate::wallet;

/// How long the home screen waits for the nodes in all, then shows what it has.
const HOME_BUDGET: Duration = Duration::from_millis(1_500);
/// How long `status` waits for each node.
const NODE_WAIT: Duration = Duration::from_secs(2);

/// One node's answer.
struct Row {
    node: usize,
    address: String,
    result: Result<State, String>,
}

/// Each node in turn, the state of `account`, within `budget` in all (each at most `each`).
async fn survey(
    session: &mut Session,
    base: &kestrel_wallet::anchor::Anchor,
    account: &Address,
    addresses: &[String],
    budget: Duration,
    each: Duration,
) -> Result<Vec<Row>, Failed> {
    let started = Instant::now();
    let mut rows = Vec::new();
    for node in 0..session.nodes() {
        let left = budget.saturating_sub(started.elapsed());
        let result = if left.is_zero() {
            Err("not asked: out of time".into())
        } else {
            session
                .state_of(node, base, account, left.min(each))
                .await?
        };
        rows.push(Row {
            node,
            address: addresses.get(node).cloned().unwrap_or_default(),
            result,
        });
    }
    Ok(rows)
}

/// The newest verified state among the rows.
fn newest(rows: &[Row]) -> Option<&State> {
    rows.iter()
        .filter_map(|r| r.result.as_ref().ok())
        .max_by_key(|s| s.anchor.header.height)
}

fn age(state: &State) -> String {
    let now = output::now_ms();
    let at = state.anchor.header.timestamp_ms;
    if at > now {
        "now".into()
    } else {
        format!("{} ago", output::span(now - at))
    }
}

/// Each node's ingress address, as the chain lists them.
fn addresses(chain: &Chain) -> Vec<String> {
    chain.nodes.iter().map(|(_, a)| a.to_string()).collect()
}

/// The account `status` asks about: this wallet's, or (no wallet) the all-zero one, whose
/// absence proof proves the header just the same.
async fn account_or_any(
    ctx: &commonware_runtime::tokio::Context,
) -> Result<(Option<Address>, Address), Failed> {
    let mine = account::maybe_address(ctx).await?;
    Ok((mine, mine.unwrap_or_else(|| Address::from_hash([0; 32]))))
}

/// `kestrel status`: a table, one row per node.
pub fn status(json: bool, node: Option<usize>) -> Result<(), Failed> {
    let mut chain = chain::select(&account::home()?, node)?;
    let dir = wallet::wallet_dir()?;
    wallet::with_runtime(&dir, move |ctx| async move {
        let (_, account) = account_or_any(&ctx).await?;
        let store = account::store(&ctx, &chain.pins, json).await?;
        let listed = addresses(&chain);
        let mut session = Session::connect(ctx.child("net"), &mut chain)?;
        let budget = NODE_WAIT * u32::try_from(session.nodes()).unwrap_or(u32::MAX);
        let rows = survey(
            &mut session,
            store.anchor(),
            &account,
            &listed,
            budget,
            NODE_WAIT,
        )
        .await?;
        let answered = rows.iter().filter(|r| r.result.is_ok()).count();
        if json {
            let nodes: Vec<_> = rows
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
                "answered": answered,
                "height": newest(&rows).map(|s| s.anchor.header.height),
            })));
        } else {
            output::out(&status_text(&rows, Ink::of(Stream::Out)));
        }
        if answered == 0 {
            return Err(Failed {
                text: "No node answered with verified data. Is the devnet running? Start it with scripts/devnet.sh, then try again.".into(),
                code: 2,
            });
        }
        Ok(())
    })?
}

fn status_text(rows: &[Row], ink: Ink) -> String {
    let mut table = Table::new();
    table
        .load_style(presets::UTF8_FULL_CONDENSED.with_rounded_corners())
        .set_header(vec!["Node", "Address", "Height", "Last block", ""]);
    for row in rows {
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
    let answered = rows.iter().filter(|r| r.result.is_ok()).count();
    let summary = format!(
        "{answered}/{} nodes verified{}",
        rows.len(),
        newest(rows).map_or(String::new(), |s| format!(
            " · block {} · {}",
            output::thousands(s.anchor.header.height),
            age(s)
        ))
    );
    let indented: Vec<String> = table.lines().map(|l| format!("  {l}")).collect();
    format!(
        "{}\n\n{}\n\n  {}",
        ui::rule(ink, "Status", ui::width()),
        indented.join("\n"),
        paint(ink, Style::Dim, &summary)
    )
}

/// What the home screen shows, gathered within [`HOME_BUDGET`].
struct Home {
    address: Option<Address>,
    /// The verified balance, or why there is none.
    balance: Result<u64, String>,
    height: Option<u64>,
    answered: usize,
    nodes: usize,
}

/// Bare `kestrel`: the chain's height and nodes, the balance and the address, and what to run.
pub fn home(json: bool) -> Result<(), Failed> {
    let gathered = gather(json);
    let home =
        match gathered {
            Ok(home) => home,
            // No chain (a release build, no devnet, another command running): the rest still shows.
            Err(failed) => {
                let dir = wallet::wallet_dir()?;
                let address = wallet::with_runtime(&dir, |ctx| async move {
                    account::maybe_address(&ctx).await
                })??;
                Home {
                    address,
                    balance: Err(failed.text),
                    height: None,
                    answered: 0,
                    nodes: 0,
                }
            }
        };
    if json {
        output::out(&output::json(json!({
            "address": home.address.map(|a| a.encode()),
            "balance": home.balance.as_ref().ok(),
            "height": home.height,
            "answered": home.answered,
            "nodes": home.nodes,
        })));
    } else {
        let ink = Ink::of(Stream::Out);
        // The title line carries the chain's state (X1e's label first, then the chain).
        let title = if Stream::Out.claim_label() {
            format!(
                "{}\n\n",
                ui::title(
                    ink,
                    &format!("{} · {}", output::title_text(), chain_line(&home))
                )
            )
        } else {
            String::new()
        };
        let _ = Stream::Out.write(&format!("{title}{}\n", home_text(&home, ink, ui::width())));
    }
    Ok(())
}

fn gather(json: bool) -> Result<Home, Failed> {
    let mut chain = chain::select(&account::home()?, None)?;
    let dir = wallet::wallet_dir()?;
    wallet::with_runtime(&dir, move |ctx| async move {
        let (address, account) = account_or_any(&ctx).await?;
        let store = account::store(&ctx, &chain.pins, json).await?;
        let listed = addresses(&chain);
        let mut session = Session::connect(ctx.child("net"), &mut chain)?;
        let nodes = session.nodes();
        let rows = survey(
            &mut session,
            store.anchor(),
            &account,
            &listed,
            HOME_BUDGET,
            HOME_BUDGET,
        )
        .await?;
        let answered = rows.iter().filter(|r| r.result.is_ok()).count();
        let Some(state) = newest(&rows) else {
            return Ok(Home {
                address,
                balance: Err("offline: no node answered".into()),
                height: None,
                answered,
                nodes,
            });
        };
        let (height, units) = (
            state.anchor.header.height,
            state.leaf.map_or(0, |l| l.balance),
        );
        // W2: what is shown is saved first, as `balance` does.
        if address.is_some() {
            account::commit(
                store,
                Change {
                    anchor: state.finalization.clone().map(|f| (state.anchor, f)),
                    balance: Some((height, units)),
                    objects: Vec::new(),
                },
            )
            .await?;
        }
        Ok(Home {
            address,
            balance: if address.is_some() {
                Ok(units)
            } else {
                Err("no wallet yet: kestrel wallet create".into())
            },
            height: Some(height),
            answered,
            nodes,
        })
    })?
}

/// The title line's chain part: `block 131,825 · 4/4 nodes`.
fn chain_line(home: &Home) -> String {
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
fn home_text(home: &Home, ink: Ink, width: usize) -> String {
    const LABEL: usize = 8;
    let mut lines = Vec::new();
    lines.push(match &home.balance {
        Ok(units) => ui::field("Balance", LABEL, &paint(ink, Style::Bold, &amount(*units))),
        Err(_) => ui::field("Balance", LABEL, &paint(ink, Style::Dim, "—")),
    });
    lines.push(match &home.address {
        Some(a) => ui::field_address("Address", LABEL, &a.encode(), width),
        None => ui::field(
            "Address",
            LABEL,
            &paint(ink, Style::Dim, "kestrel wallet create"),
        ),
    });
    lines.push(String::new());
    let menu = |label: &str, items: &str| ui::field(label, LABEL, &paint(ink, Style::Dim, items));
    lines.push(menu("Wallet", "send · receive · balance · history"));
    lines.push(menu("Network", "status · devnet"));
    lines.push(menu("Node", "node start"));
    lines.push(String::new());
    if let Err(why) = &home.balance {
        lines.push(ui::note(ink, why, width));
    }
    lines.push(format!(
        "  {}",
        paint(ink, Style::Dim, "kestrel help shows every command.")
    ));
    lines.join("\n")
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
