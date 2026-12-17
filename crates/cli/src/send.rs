//! `kestrel send <amount> <address>` (plan Task 12; wallet-trust H2, H3, P3; network T1).
//!
//! The address is checked before anything else, offline. The command then proves the
//! account's state, shows the full address, amount and fee, and asks. After a yes it sends the
//! signed transfer to every node, watches the account's proven nonce, and once it has
//! advanced finds the transfer's receipt in the blocks since. "✔" means that receipt was
//! verified on a finalized block and saved (H2); 30 s without one gives P3's lines.

use std::time::{Duration, Instant};

use commonware_runtime::Supervisor as _;
use kestrel_crypto::address::Address;
use kestrel_crypto::composite::CompositeSigningKey;
use kestrel_execution::ledger::execute::cost;
use kestrel_protocol::receipts::Fields;
use kestrel_protocol::tx::{Keys, TRANSFER};
use kestrel_wallet::store::{Change, Kind};
use kestrel_wallet::tx::Transfer;
use serde_json::json;

use crate::account::{self, Failed, hex};
use crate::chain::Chain;
use crate::output::{self, Stream, amounts};
use crate::session::{Found, Lookup, Session};
use crate::ui::{self, Ink};
use crate::wallet::{self, Term};

/// P3: how long `send` waits for the receipt.
const WAIT: Duration = Duration::from_secs(30);
/// How often the transfer is sent again to every node while it waits (T1).
const RESUBMIT: Duration = Duration::from_millis(250);
/// How long the first requests wait for a node, and the later ones while `send` waits.
const FIRST: Duration = Duration::from_secs(10);
const ANSWER: Duration = Duration::from_secs(1);
/// The pause between state checks.
const POLL: Duration = Duration::from_millis(50);

/// The address typed, with the ASCII spaces of its groups removed, then decoded exactly
/// (crypto A2). Refused before any connection, naming the failed check.
pub fn parse_address(words: &[String]) -> Result<Address, Failed> {
    let typed: String = words.concat().chars().filter(|c| *c != ' ').collect();
    Address::decode(&typed).map_err(|e| {
        Failed::from(format!(
            "That is not a valid address ({e}). Check it and try again; nothing was sent."
        ))
    })
}

/// The confirmation: the full address in groups of four, the amount and the fee aligned.
pub fn confirmation(ink: Ink, to: &Address, amount: u64, fee: u64, width: usize) -> String {
    let shown = amounts(&[amount, fee]);
    format!(
        "{}\n\n{}\n{}\n{}\n",
        ui::rule(ink, "Send", width),
        ui::field_address("To", 6, &to.encode(), width),
        ui::field("Amount", 6, &shown[0]),
        ui::field("Fee", 6, &shown[1]),
    )
}

/// P3's line when no receipt came within the wait: H3's when the nonce advanced.
pub fn unconfirmed(tx_id: &[u8; 32], nonce_advanced: bool) -> String {
    if nonce_advanced {
        "Nonce advanced; payment unconfirmed".into()
    } else {
        format!(
            "Sent but not yet verified (tx {}…). Check kestrel balance before sending again.",
            hex(&tx_id[..2])
        )
    }
}

/// What `send` was given, or, at a terminal, asks for: the address first, then the amount,
/// each checked as it is typed (owner, 2026-12-16). A script must pass both.
fn guided(
    term: &mut Term<'_>,
    amount: Option<&str>,
    to: &[String],
) -> Result<(Address, u64), Failed> {
    let missing = || {
        Failed::from(
            "kestrel send needs an amount and an address, such as kestrel send 5 k1q7…; at a terminal it asks for them."
                .to_string(),
        )
    };
    let to = if to.is_empty() {
        term.typed("To", |t| {
            parse_address(&[t.to_string()]).map_err(|f| f.text)
        })?
        .ok_or_else(missing)?
    } else {
        parse_address(to)?
    };
    let amount = match amount {
        Some(a) => output::parse_amount(a)?,
        None => term
            .typed("Amount (KSTL)", output::parse_amount)?
            .ok_or_else(missing)?,
    };
    Ok((to, amount))
}

pub fn run(
    json: bool,
    node: Option<usize>,
    amount_arg: Option<&str>,
    to: &[String],
) -> Result<(), Failed> {
    // `kestrel send <address>` alone: the one argument is the address, not an amount.
    let only_address;
    let (amount, to) = match (amount_arg, to) {
        (Some(a), []) if a.starts_with("k1") => {
            only_address = [a.to_string()];
            (None, &only_address[..])
        }
        (a, t) => (a, t),
    };
    // A typed address is checked offline before anything else (crypto A2).
    if !to.is_empty() {
        parse_address(to)?;
    }
    let mut term = Term::answers()?;
    let guided_here = to.is_empty() || amount.is_none();
    let (to, amount) = guided(&mut term, amount, to)?;
    let mut chain = crate::chain::select(&account::home()?, node)?;
    let dir = wallet::wallet_dir()?;
    wallet::with_runtime(&dir, move |ctx| async move {
        let passphrase = if account::sealed(&ctx).await? {
            Some(term.ask("Passphrase: ", true)?)
        } else {
            None
        };
        let keys = account::unlock(&ctx, passphrase.as_deref().map(String::as_str)).await?;
        drop(passphrase);
        let key_error = |e| Failed::from(format!("Cannot open the wallet: {e}."));
        let payer = Payer {
            address: account::address(&keys)?,
            signing: keys.spending_key().map_err(key_error)?,
            tx_keys: keys.tx_keys().map_err(key_error)?,
            own: true,
            empty: "This wallet has no KSTL yet. Run kestrel receive and ask someone to send you some.",
        };
        drop(keys);
        pay(
            &ctx,
            &mut chain,
            json,
            payer,
            to,
            amount,
            Some((&mut term, guided_here)),
        )
        .await
    })?
}

/// Who pays: this wallet's account, or (the faucet, network D7) the devnet's test account 65.
pub struct Payer {
    pub address: Address,
    pub signing: CompositeSigningKey,
    pub tx_keys: Keys,
    /// Whether it is this wallet's own account: only then is its balance stored (W2).
    pub own: bool,
    /// Said when the payer's account does not exist.
    pub empty: &'static str,
}

/// Proves the payer's state, shows the payment and (with `ask`: the terminal and whether the
/// prompts ran) asks, then sends it and waits for its verified, saved receipt (H2; P3).
pub async fn pay(
    ctx: &commonware_runtime::tokio::Context,
    chain: &mut Chain,
    json: bool,
    payer: Payer,
    to: Address,
    amount: u64,
    ask: Option<(&mut Term<'_>, bool)>,
) -> Result<(), Failed> {
    let Payer {
        address: me,
        signing,
        tx_keys,
        own,
        empty,
    } = payer;
    let store = account::store(ctx, &chain.pins, json).await?;
    let mut session = Session::connect(ctx.child("net"), chain)?;
    let mine = session.state(store.anchor(), &me, FIRST).await?;
    let Some(leaf) = mine.leaf else {
        return Err(Failed::from(empty.to_string()));
    };
    let base = mine.anchor;
    let store = account::commit(
        store,
        Change {
            anchor: mine.finalization.map(|f| (base, f)),
            balance: own.then_some((base.header.height, leaf.balance)),
            objects: Vec::new(),
        },
    )
    .await?;
    let exists = session.state(&base, &to, FIRST).await?.leaf.is_some();
    let transfer = Transfer {
        sender: me,
        nonce: leaf.nonce,
        recent: base.digest,
        keys: (!leaf.has_keys).then_some(tx_keys),
        to,
        amount,
        tip: 0,
    };
    let fee = cost(&chain.params, &transfer.unsigned(&chain.params), !exists)
        .ok_or_else(|| Failed::from("That amount is too large.".to_string()))?;
    let total = amount.saturating_add(fee);
    if total > leaf.balance {
        return Err(Failed::from(format!(
            "Not enough KSTL: the balance is {} and this payment needs {} with its fee.",
            output::amount(leaf.balance),
            output::amount(total)
        )));
    }
    // With --json stdout holds only the object: the confirmation goes to stderr.
    let (say, stream): (fn(&str), Stream) = if json {
        (output::err, Stream::Err)
    } else {
        (output::out, Stream::Out)
    };
    if let Some((term, guided)) = ask {
        if guided {
            // A blank line after the answered prompts.
            say("");
        }
        say(&confirmation(
            Ink::of(stream),
            &to,
            amount,
            fee,
            ui::width(),
        ));
        let asked = Instant::now();
        if !term.choose_once("Send?", "Yes, send it", "No")? {
            return Err(Failed::from("Nothing was sent.".to_string()));
        }
        session.exclude(asked.elapsed());
    }
    let tx = transfer
        .sign(&signing, &chain.params)
        .map_err(|e| Failed::from(format!("Cannot sign the payment: {e}.")))?;
    let (tx_id, bytes) = (tx.id(), tx.encode());
    let started = Instant::now();
    let progress = Progress::new(json);
    let found = wait(
        &mut session,
        &base,
        &me,
        leaf.nonce,
        &tx_id,
        &bytes,
        &progress,
    )
    .await?;
    progress.clear();
    let seconds = started.elapsed().as_secs_f64();
    let Some(found) = found.receipt else {
        let line = unconfirmed(&tx_id, found.nonce_advanced);
        return Err(Failed::from(line));
    };
    let fields = Fields::decode(&found.verified.receipt).ok_or_else(|| {
        Failed::from("The node sent a receipt of an unknown version.".to_string())
    })?;
    // H2: the proved receipt is this payment's, to this recipient, before it is saved.
    if fields.recipient != *to.hash() || fields.amount != amount {
        return Err(Failed::from(
            "The proved receipt names another payment; nothing is shown as verified.".to_string(),
        ));
    }
    let saved = found
        .proof
        .encode()
        .map_err(|e| Failed::from(format!("Cannot save the receipt: {e:?}.")))?;
    let height = found.verified.height;
    account::commit(
        store,
        Change {
            anchor: Some((found.anchor, found.finalization)),
            balance: None,
            objects: vec![(Kind::Proof, saved)],
        },
    )
    .await?;
    if json {
        output::out(&output::json(json!({
            "tx": hex(&tx_id),
            "status": fields.status,
            "finalized": fields.status == 0 && fields.tx_type == TRANSFER,
            "seconds": (seconds * 10.0).round() / 10.0,
            "height": height,
            "amount": amount,
            "fee": fields.fee_paid,
            "to": to.encode(),
        })));
    } else if fields.status == 0 && fields.tx_type == TRANSFER {
        output::out(&format!(
            "\n{}",
            ui::ok(
                Ink::of(Stream::Out),
                &format!(
                    "Finalized in {seconds:.1} s · block {}",
                    output::thousands(height)
                )
            )
        ));
    } else {
        return Err(Failed::from(format!(
            "The payment was finalized but failed (status {}, type {}); only its fee was charged.",
            fields.status, fields.tx_type
        )));
    }
    Ok(())
}

/// What the wait found: the verified receipt, or whether the nonce advanced without one.
struct Waited {
    receipt: Option<Found>,
    nonce_advanced: bool,
}

/// Sends the transfer to every node, again each [`RESUBMIT`], until the account's proven
/// nonce passes `nonce`; then finds the receipt for `tx_id` in the blocks above the last
/// height proven without it. Each block is accepted through E4 from `base`, the committed
/// anchor, below every block that can hold the transfer.
async fn wait(
    session: &mut Session,
    base: &kestrel_wallet::anchor::Anchor,
    me: &Address,
    nonce: u64,
    tx_id: &[u8; 32],
    tx: &[u8],
    progress: &Progress,
) -> Result<Waited, Failed> {
    // The highest height proven without the transfer, and the lowest proven with it. The
    // transfer cannot be in a block finalized before it was sent, so the search starts at
    // the height proven just before sending.
    let mut without = base.header.height;
    let mut with = None;
    let before = session.state(base, me, ANSWER).await?;
    match before.leaf {
        Some(leaf) if leaf.nonce > nonce => {
            return Err(Failed::from(
                "Another payment from this wallet used the same nonce; nothing was sent. Try again."
                    .to_string(),
            ));
        }
        _ => without = without.max(before.anchor.header.height),
    }
    let started = Instant::now();
    let mut resubmit = started;
    while with.is_none() && started.elapsed() < WAIT {
        if resubmit <= Instant::now() {
            session.submit(tx).await;
            resubmit = Instant::now() + RESUBMIT;
        }
        progress.show(started);
        session.sleep(POLL).await;
        let state = session.state(base, me, ANSWER).await?;
        let height = state.anchor.header.height;
        match state.leaf {
            Some(leaf) if leaf.nonce > nonce => with = Some(height),
            _ => without = without.max(height),
        }
    }
    let Some(with) = with else {
        return Ok(Waited {
            receipt: None,
            nonce_advanced: false,
        });
    };
    for height in without + 1..=with {
        let mut held = None;
        let mut index = 0;
        loop {
            if started.elapsed() >= WAIT {
                return Ok(Waited {
                    receipt: None,
                    nonce_advanced: true,
                });
            }
            progress.show(started);
            let found = match session.receipt(base, height, index, held.as_ref()).await? {
                Lookup::Found(found) => *found,
                Lookup::Absent => break,
                Lookup::NotYet => {
                    session.sleep(POLL).await;
                    continue;
                }
            };
            if Fields::decode(&found.verified.receipt).is_some_and(|f| f.tx_id == *tx_id) {
                return Ok(Waited {
                    receipt: Some(found),
                    nonce_advanced: true,
                });
            }
            index += 1;
            if index >= found.leaf_count {
                break;
            }
            held = Some((found.anchor, found.finalization));
        }
    }
    Ok(Waited {
        receipt: None,
        nonce_advanced: true,
    })
}

/// The spinner while `send` waits, on a terminal only. It moves when `wait` polls (about every
/// 50–100 ms): no ticker thread.
struct Progress {
    bar: Option<indicatif::ProgressBar>,
}

impl Progress {
    fn new(json: bool) -> Self {
        let bar = (!json && Stream::Out.is_terminal()).then(|| {
            let bar = indicatif::ProgressBar::with_draw_target(
                None,
                indicatif::ProgressDrawTarget::stdout(),
            );
            if let Ok(style) =
                indicatif::ProgressStyle::with_template("  {spinner:.cyan} {msg:.dim}")
            {
                bar.set_style(style.tick_chars("⠋⠙⠹⠸⠼⠴⠦⠧⠇⠏ "));
            }
            bar
        });
        Self { bar }
    }

    fn show(&self, started: Instant) {
        if let Some(bar) = &self.bar {
            bar.set_message(format!(
                "Waiting for verified finality… {:.1} s",
                started.elapsed().as_secs_f64()
            ));
            bar.tick();
        }
    }

    fn clear(&self) {
        if let Some(bar) = &self.bar {
            bar.finish_and_clear();
        }
    }
}

#[cfg(test)]
#[path = "send_tests.rs"]
mod tests;
