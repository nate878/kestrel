//! The home screen (bare `kestrel`) and `kestrel status` (owner, 2026-12-16; plan P-4). Both ask
//! each node the existing state query (S1): no new query kind. They show only what verified,
//! commit the newest accepted anchor before showing anything that rests on it (W2), and stop
//! on a conflict between two verified replies at one height (C5). "Nodes" counts the nodes
//! whose state verified; a block's age is the newest verified header's time (its proposer's
//! clock) against this computer's, with P2's mark when stale.

use std::time::{Duration, Instant};

use commonware_runtime::Supervisor as _;
use kestrel_crypto::address::Address;
use kestrel_wallet::store::{Change, WalletStore};

use crate::account::{self, Failed};
use crate::chain::{self, Chain};
use crate::output;
use crate::session::{Failure, Session, State, Stop};
use crate::wallet;

#[path = "status_view.rs"]
mod view;

/// How long the home screen waits for the nodes in all.
const HOME_BUDGET: Duration = Duration::from_millis(1_500);
/// How long `status` waits for each node.
const NODE_WAIT: Duration = Duration::from_secs(2);
/// The least any one node is given, however many there are.
const NODE_FLOOR: Duration = Duration::from_millis(300);

/// One node's answer, under its number in the devnet.
pub struct Row {
    pub node: usize,
    pub address: String,
    pub result: Result<State, String>,
}

/// What a survey found and committed.
pub struct Survey {
    pub rows: Vec<Row>,
    /// The newest verified state's index in `rows`.
    pub newest: Option<usize>,
    /// P2's mark for the newest verified header, when stale.
    pub stale: Option<String>,
}

impl Survey {
    pub fn answered(&self) -> usize {
        self.rows.iter().filter(|r| r.result.is_ok()).count()
    }

    pub fn newest_state(&self) -> Option<&State> {
        self.newest.and_then(|i| self.rows[i].result.as_ref().ok())
    }
}

/// Each node in turn, the state of `account`: each node gets an equal share of `budget` (at
/// least [`NODE_FLOOR`], at most `each`), so a silent node cannot use up the others' time.
/// Two verified replies at one height with different digests stop the command (C5).
async fn survey(
    session: &mut Session,
    chain: &Chain,
    base: &kestrel_wallet::anchor::Anchor,
    account: &Address,
    budget: Duration,
    each: Duration,
) -> Result<Survey, Failed> {
    let started = Instant::now();
    let n = u32::try_from(session.nodes().max(1)).unwrap_or(u32::MAX);
    let share = (budget / n).clamp(NODE_FLOOR, each);
    let mut rows: Vec<Row> = Vec::new();
    for i in 0..session.nodes() {
        let left = budget.saturating_sub(started.elapsed());
        let result = if left.is_zero() {
            Err("not asked: out of time".into())
        } else {
            session.state_of(i, base, account, left.min(share)).await?
        };
        if let Ok(state) = &result {
            let conflict = rows.iter().filter_map(|r| r.result.as_ref().ok()).any(|o| {
                o.anchor.header.height == state.anchor.header.height
                    && o.anchor.digest != state.anchor.digest
            });
            if conflict {
                return Err(Stop::Alarm.into());
            }
        }
        rows.push(Row {
            node: chain.numbers.get(i).copied().unwrap_or(i),
            address: chain
                .nodes
                .get(i)
                .map(|(_, a)| kestrel_node::config::shown(a))
                .unwrap_or_default(),
            result,
        });
    }
    let newest = rows
        .iter()
        .enumerate()
        .filter_map(|(i, r)| r.result.as_ref().ok().map(|s| (i, s.anchor.header.height)))
        .max_by_key(|(_, h)| *h)
        .map(|(i, _)| i);
    let stale = newest
        .and_then(|i| rows[i].result.as_ref().ok())
        .and_then(|s| output::stale_mark(s.anchor.header.timestamp_ms, output::now_ms()));
    Ok(Survey {
        rows,
        newest,
        stale,
    })
}

/// P1 when no node verified: bad data from any node is an error (exit 2); silence alone is
/// "offline" (`None`).
fn none_verified(session: &Session, survey: &Survey) -> Option<Failed> {
    if survey.answered() > 0 {
        return None;
    }
    let bad: Vec<Failure> = survey
        .rows
        .iter()
        .enumerate()
        .filter(|(i, _)| session.is_bad(*i))
        .map(|(_, r)| Failure {
            node: format!("node {}", r.node),
            why: r.result.as_ref().err().cloned().unwrap_or_default(),
            bad_data: true,
        })
        .collect();
    (!bad.is_empty()).then(|| Stop::AllFailed(bad).into())
}

/// W2: the newest accepted anchor (and, for a wallet, its balance) is committed before any of
/// it is shown, with or without a wallet.
async fn settle(
    store: WalletStore<commonware_runtime::tokio::Context>,
    survey: &Survey,
    wallet: bool,
) -> Result<(), Failed> {
    let Some(state) = survey.newest_state() else {
        return Ok(());
    };
    let change = Change {
        anchor: state.finalization.clone().map(|f| (state.anchor, f)),
        balance: wallet.then(|| {
            (
                state.anchor.header.height,
                state.leaf.map_or(0, |l| l.balance),
            )
        }),
        objects: Vec::new(),
    };
    if change.anchor.is_some() || change.balance.is_some() {
        account::commit(store, change).await?;
    }
    Ok(())
}

/// The account asked about: this wallet's, or (no wallet) the all-zero one, whose absence
/// proof proves the header just the same.
fn asked(wallet: Option<Address>) -> Address {
    wallet.unwrap_or_else(|| Address::from_hash([0; 32]))
}

/// `kestrel status`: a table, one row per node. Exit status 2 when none verified.
pub fn status(json: bool, node: Option<usize>) -> Result<(), Failed> {
    let mut chain = chain::select(&account::home()?, node)?;
    let dir = wallet::wallet_dir()?;
    wallet::with_runtime(&dir, move |ctx| async move {
        let wallet = account::maybe_address(&ctx).await?;
        let store = account::store(&ctx, &chain.pins, json).await?;
        let base = *store.anchor();
        let mut session = Session::connect(ctx.child("net"), &mut chain)?;
        let budget = NODE_WAIT * u32::try_from(session.nodes()).unwrap_or(u32::MAX);
        let found = survey(
            &mut session,
            &chain,
            &base,
            &asked(wallet),
            budget,
            NODE_WAIT,
        )
        .await?;
        settle(store, &found, wallet.is_some()).await?;
        // Rendered while the client lock is still held (X1e): `chain` lives to the end.
        view::print_status(json, &found);
        let stop = none_verified(&session, &found);
        drop(chain);
        match (stop, found.answered()) {
            (Some(failed), _) => Err(failed),
            (None, 0) => Err(Failed {
                text: "Could not reach the devnet: no node answered. Is it running? Start it with scripts/devnet.sh, then try again.".into(),
                code: 2,
            }),
            _ => Ok(()),
        }
    })?
}

/// What the home screen shows.
pub struct Home {
    pub address: Option<Address>,
    /// The verified, committed balance, if any.
    pub balance: Option<u64>,
    pub height: Option<u64>,
    pub answered: usize,
    pub nodes: usize,
    /// One line on what is missing and what to do, or P2's mark.
    pub note: Option<String>,
}

/// Bare `kestrel`: the chain's newest verified block and nodes, the balance and the address,
/// and the commands. Only a build with no chain (no `devnet` feature) shows it without one;
/// in a devnet build anything that stops a wallet command stops it too.
pub fn home(json: bool, node: Option<usize>) -> Result<(), Failed> {
    let dir = wallet::wallet_dir()?;
    let mut chain =
        match chain::select(&account::home()?, node) {
            Ok(chain) => chain,
            Err(why) if !output::devnet() => {
                let address = wallet::with_runtime(&dir, |ctx| async move {
                    account::maybe_address(&ctx).await
                })??;
                view::print_home(
                    json,
                    &Home {
                        address,
                        balance: None,
                        height: None,
                        answered: 0,
                        nodes: 0,
                        note: Some(why),
                    },
                );
                return Ok(());
            }
            Err(why) => return Err(why.into()),
        };
    wallet::with_runtime(&dir, move |ctx| async move {
        let wallet = account::maybe_address(&ctx).await?;
        // A reset notice (X1d) goes to stderr, so stdout's first line stays the home title.
        let store = account::store(&ctx, &chain.pins, true).await?;
        let base = *store.anchor();
        let mut session = Session::connect(ctx.child("net"), &mut chain)?;
        let found = survey(
            &mut session,
            &chain,
            &base,
            &asked(wallet),
            HOME_BUDGET,
            HOME_BUDGET,
        )
        .await?;
        if let Some(failed) = none_verified(&session, &found) {
            return Err(failed);
        }
        settle(store, &found, wallet.is_some()).await?;
        let newest = found.newest_state();
        let note = match (&found.stale, newest, wallet) {
            (Some(mark), _, _) => Some(mark.trim_matches(['(', ')']).to_string()),
            (None, None, _) => Some(
                "Offline: no node answered. Is the devnet running? Start it with scripts/devnet.sh."
                    .into(),
            ),
            (None, Some(_), None) => Some("No wallet yet: run kestrel wallet create.".into()),
            (None, Some(_), Some(_)) => None,
        };
        view::print_home(
            json,
            &Home {
                address: wallet,
                balance: wallet.and(newest.map(|s| s.leaf.map_or(0, |l| l.balance))),
                height: newest.map(|s| s.anchor.header.height),
                answered: found.answered(),
                nodes: found.rows.len(),
                note,
            },
        );
        // Held through the output (X1e).
        drop(chain);
        Ok(())
    })?
}

#[cfg(test)]
#[path = "status_tests.rs"]
mod tests;
