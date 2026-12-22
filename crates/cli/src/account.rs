//! `kestrel receive`, `balance` and `history` (plan Task 12), and what every wallet command
//! shares: unlocking the keys, opening the wallet's store for the command's chain, and saying
//! why a command stopped.

use std::path::PathBuf;

use commonware_runtime::{Supervisor as _, tokio};
use kestrel_crypto::address::Address;
use kestrel_protocol::header::{HEADER_M1, Header};
use kestrel_protocol::receipts::Fields;
use kestrel_wallet::anchor::{Anchor, Pins};
use kestrel_wallet::keys::Keys;
use kestrel_wallet::proof::{Anchor as ProofAnchor, ReceiptProof};
use kestrel_wallet::store::{Change, Kind, Opened, WalletStore};
use serde_json::json;

use crate::chain::{self, Chain};
use crate::output::{self, Stream, amount, amounts};
use crate::session::{Session, Stop};
use crate::ui::{self, Ink, Style, paint};
use crate::wallet;

/// Why a command stopped: one line saying what happened and what to do, and its exit status.
#[derive(Debug)]
pub struct Failed {
    pub text: String,
    pub code: u8,
}

impl From<String> for Failed {
    fn from(text: String) -> Self {
        Self { text, code: 1 }
    }
}

impl From<wallet::Error> for Failed {
    fn from(e: wallet::Error) -> Self {
        e.to_string().into()
    }
}

impl From<Stop> for Failed {
    fn from(stop: Stop) -> Self {
        Self {
            text: stop_text(&stop),
            code: if matches!(stop, Stop::Other(_)) { 1 } else { 2 },
        }
    }
}

/// The line for a stopped command (P1, B2, C5).
pub fn stop_text(stop: &Stop) -> String {
    match stop {
        Stop::Budget(e) => e.to_string(),
        Stop::Alarm => "TRUST ALARM: the chain data for epoch 0 conflicts with what this wallet verified. Do not send. Report this to the Kestrel maintainers.".into(),
        Stop::AllFailed(failures) => match failures.iter().rev().find(|f| f.bad_data) {
            Some(last) => format!(
                "Could not verify: every node sent data that failed verification (last: {}, {}).",
                last.node, last.why
            ),
            None => match failures.last() {
                Some(last) => format!(
                    "Could not reach the devnet: no node answered (last: {}, {}). Is it running? Start it with scripts/devnet.sh, then try again.",
                    last.node, last.why
                ),
                None => "Could not verify: no node is left to ask.".into(),
            },
        },
        Stop::Other(text) => text.clone(),
    }
}

/// `$HOME`.
pub fn home() -> Result<PathBuf, Failed> {
    std::env::var_os("HOME")
        .map(PathBuf::from)
        .ok_or_else(|| Failed::from("HOME is not set.".to_string()))
}

fn key_error(e: kestrel_wallet::keys::Error) -> Failed {
    match e {
        kestrel_wallet::keys::Error::NoWallet => Failed::from(
            "There is no wallet here yet. Create one with kestrel wallet create, or restore one with kestrel wallet restore."
                .to_string(),
        ),
        kestrel_wallet::keys::Error::WrongPassphrase => {
            Failed::from("Wrong passphrase. Nothing was changed.".to_string())
        }
        e => Failed::from(format!("Cannot open the wallet: {e}.")),
    }
}

/// The wallet's keys, opened under `passphrase` (none for a wallet without one).
pub async fn unlock(context: &tokio::Context, passphrase: Option<&str>) -> Result<Keys, Failed> {
    Keys::open(context.child("keys"), passphrase)
        .await
        .map_err(key_error)
}

/// Whether the wallet has a passphrase, so `send` asks for it only then (owner, 2026-12-16).
pub async fn sealed(context: &tokio::Context) -> Result<bool, Failed> {
    Keys::sealed(context.child("sealed"))
        .await
        .map_err(key_error)
}

/// The wallet's address, kept in clear: no passphrase (owner, 2026-12-16).
pub async fn my_address(context: &tokio::Context) -> Result<Address, Failed> {
    Keys::address_only(context.child("keys"))
        .await
        .map_err(key_error)
}

/// The wallet's address, or `None` when there is no wallet yet; any other failure stops.
pub async fn maybe_address(context: &tokio::Context) -> Result<Option<Address>, Failed> {
    match Keys::address_only(context.child("keys")).await {
        Ok(address) => Ok(Some(address)),
        Err(kestrel_wallet::keys::Error::NoWallet) => Ok(None),
        Err(e) => Err(key_error(e)),
    }
}

pub fn address(keys: &Keys) -> Result<Address, Failed> {
    keys.address()
        .map_err(|e| Failed::from(format!("Cannot open the wallet: {e}.")))
}

/// The store for the command's chain. A re-initialised devnet's reset is committed inside
/// `open`, before this says so (X1d).
pub async fn store(
    context: &tokio::Context,
    pins: &Pins,
    json: bool,
) -> Result<WalletStore<tokio::Context>, Failed> {
    let (store, opened) = WalletStore::open(context.child("trust"), pins)
        .await
        .map_err(|e| Failed::from(format!("Cannot open the wallet's chain data: {e}.")))?;
    if opened == Opened::Reset {
        let notice =
            "The devnet was re-initialised: this is a new chain, and its history starts empty.";
        // With --json, stdout holds only the command's object.
        if json {
            output::err(notice);
        } else {
            output::out(&format!("{}\n", ui::warn(Ink::of(Stream::Out), notice)));
        }
    }
    Ok(store)
}

/// Commits `change` (W2) before anything that rests on it is shown.
pub async fn commit(
    store: WalletStore<tokio::Context>,
    change: Change,
) -> Result<WalletStore<tokio::Context>, Failed> {
    store
        .commit(change)
        .await
        .map_err(|e| Failed::from(format!("Cannot save the wallet's chain data: {e}.")))
}

/// The P2 mark for an anchor, if it is stale.
fn stale(anchor: &Anchor) -> Option<String> {
    output::stale_mark(anchor.header.timestamp_ms, output::now_ms())
}

/// `kestrel receive`: the address in full, a QR code and a copy, on a terminal.
pub fn receive(json: bool) -> Result<(), Failed> {
    let dir = wallet::wallet_dir()?;
    let address =
        wallet::with_runtime(&dir, |ctx| async move { my_address(&ctx).await })??.encode();
    if json {
        output::out(&output::json(json!({ "address": address })));
        return Ok(());
    }
    let (ink, width) = (Ink::of(Stream::Out), ui::width());
    output::out(&format!(
        "{}\n\n{}",
        ui::rule(ink, "Receive", width),
        ui::field_address("Address", 7, &address, width)
    ));
    if Stream::Out.is_terminal() {
        if let Ok(code) = qrcode::QrCode::new(address.as_bytes()) {
            use qrcode::render::unicode::Dense1x2;
            let qr = code
                .render::<Dense1x2>()
                .dark_color(Dense1x2::Light)
                .light_color(Dense1x2::Dark)
                .quiet_zone(true)
                .build();
            let qr: Vec<String> = qr.lines().map(|l| format!("  {l}")).collect();
            output::out(&format!("\n{}", qr.join("\n")));
        }
        // OSC 52: the terminal copies the address, without spaces, if it allows it.
        let _ = Stream::Out.write(&format!("\x1b]52;c;{}\x07", base64(address.as_bytes())));
        output::out(&format!(
            "\n{}",
            ui::note(ink, "Copied, if your terminal allows it.", width)
        ));
    }
    Ok(())
}

fn base64(bytes: &[u8]) -> String {
    const ABC: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::new();
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(char::from(ABC[(n >> (18 - 6 * i)) as usize & 63]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

/// `kestrel balance`: the balance proven at the newest header a node proves (S1, E4), saved
/// (W2), then shown with P2's mark when stale.
pub fn balance(json: bool, node: Option<usize>) -> Result<(), Failed> {
    let mut chain = chain::select(&home()?, node)?;
    let dir = wallet::wallet_dir()?;
    wallet::with_runtime(&dir, move |ctx| async move {
        let address = my_address(&ctx).await?;
        let store = store(&ctx, &chain.pins, json).await?;
        let mut session = Session::connect(ctx.child("net"), &mut chain)?;
        let state = session
            .state(store.anchor(), &address, std::time::Duration::from_secs(10))
            .await?;
        let units = state.leaf.map_or(0, |l| l.balance);
        let height = state.anchor.header.height;
        commit(
            store,
            Change {
                anchor: state.finalization.map(|f| (state.anchor, f)),
                balance: Some((height, units)),
                objects: Vec::new(),
            },
        )
        .await?;
        let mark = stale(&state.anchor);
        if json {
            output::out(&output::json(json!({
                "address": address.encode(),
                "balance": units,
                "height": height,
                "stale": mark,
            })));
        } else {
            let (ink, width) = (Ink::of(Stream::Out), ui::width());
            output::out(&format!(
                "{}\n\n{}\n{}",
                ui::rule(ink, "Balance", width),
                ui::field("Balance", 7, &amount(units)),
                paint(
                    ink,
                    Style::Dim,
                    &ui::field("Block", 7, &output::thousands(height))
                ),
            ));
            if let Some(mark) = mark {
                output::out(&format!(
                    "\n{}",
                    ui::warn(ink, mark.trim_matches(['(', ')']))
                ));
            }
        }
        Ok(())
    })?
}

/// One saved payment, re-verified from the pins and the committed objects alone (H2).
struct Entry {
    fields: Fields,
    height: u64,
    time_ms: u64,
}

/// H2's offline re-verification of every saved proof: its anchor bundle accepted from the
/// genesis anchor (E4), then the receipt (H1). A proof that fails is corruption: stop (W3).
async fn saved(store: &WalletStore<tokio::Context>, chain: &Chain) -> Result<Vec<Entry>, Failed> {
    let damaged = |what: &str| {
        Failed::from(format!(
            "The wallet's chain data is damaged: {what}. Run kestrel wallet restore in a new HOME to rebuild it."
        ))
    };
    let read = |e: kestrel_wallet::store::Error| {
        Failed::from(format!("Cannot read the wallet's chain data: {e}."))
    };
    let bundles = store.objects(Kind::Anchor).await.map_err(read)?;
    let genesis = Anchor::genesis(&chain.pins);
    let mut entries = Vec::new();
    for bytes in store.objects(Kind::Proof).await.map_err(read)? {
        let proof = ReceiptProof::decode(&bytes).map_err(|_| damaged("a saved proof"))?;
        let header = Header::decode(&proof.header).map_err(|_| damaged("a saved proof"))?;
        // Its anchor: the receipt's own block (kind 0), or the header it is proven under
        // through the history tree (kind 1).
        let anchored = match &proof.anchor {
            ProofAnchor::Itself => header.digest,
            ProofAnchor::History { anchor_digest, .. } => *anchor_digest,
        };
        let bundle = bundles
            .iter()
            .find(|b| {
                b.len() > HEADER_M1
                    && Header::decode(&b[..HEADER_M1]).is_ok_and(|h| h.digest == anchored)
            })
            .ok_or_else(|| damaged("a saved proof's anchor"))?;
        let anchor = genesis
            .accept(&chain.pins, &bundle[..HEADER_M1], &bundle[HEADER_M1..])
            .ok()
            .flatten()
            .ok_or_else(|| damaged("a saved anchor"))?;
        let at = Header::decode(&anchor.header.encode()).map_err(|_| damaged("a saved anchor"))?;
        let verified = proof
            .verify(&at, header.height, proof.index)
            .map_err(|_| damaged("a saved proof"))?;
        let fields = Fields::decode(&verified.receipt).ok_or_else(|| damaged("a saved receipt"))?;
        entries.push(Entry {
            fields,
            height: verified.height,
            time_ms: anchor.header.timestamp_ms,
        });
    }
    Ok(entries)
}

/// `kestrel history`: the payments this wallet sent, each verified (H2, H4).
pub fn history(json: bool, node: Option<usize>) -> Result<(), Failed> {
    let chain = chain::select(&home()?, node)?;
    let dir = wallet::wallet_dir()?;
    wallet::with_runtime(&dir, move |ctx| async move {
        let me = my_address(&ctx).await?;
        let store = store(&ctx, &chain.pins, json).await?;
        let entries = saved(&store, &chain).await?;
        if json {
            let payments: Vec<_> = entries
                .iter()
                .map(|e| {
                    json!({
                        "direction": direction(&e.fields, &me),
                        "verified": true,
                        "type": e.fields.tx_type,
                        "status": e.fields.status,
                        "amount": e.fields.amount,
                        "fee": e.fields.fee_paid,
                        "to": Address::from_hash(e.fields.recipient).encode(),
                        "height": e.height,
                        "time_ms": e.time_ms,
                        "tx": hex(&e.fields.tx_id),
                    })
                })
                .collect();
            output::out(&output::json(json!({ "payments": payments })));
            return Ok(());
        }
        output::out(&history_text(&entries, &me, Stream::Out));
        Ok(())
    })?
}

/// The history as a bordered table (owner, 2026-12-16), then each payment's address in full,
/// in groups of four, under its number: an address is never shortened.
fn history_text(entries: &[Entry], me: &Address, stream: Stream) -> String {
    use comfy_table::{CellAlignment, Table, presets};
    let (ink, width) = (Ink::of(stream), ui::width());
    let mut blocks = vec![ui::rule(ink, "History", width)];
    if entries.is_empty() {
        blocks.push(ui::wrap("No payments sent from this wallet yet.", 2, width));
    } else {
        // Each column aligned on its own decimal point: the integer parts are padded alike.
        let sent = amounts(&entries.iter().map(|e| e.fields.amount).collect::<Vec<_>>());
        let fees = amounts(
            &entries
                .iter()
                .map(|e| e.fields.fee_paid)
                .collect::<Vec<_>>(),
        );
        let mut table = Table::new();
        table
            .load_style(presets::UTF8_FULL_CONDENSED.with_rounded_corners())
            .set_header(vec!["", "Payment", "Amount", "Fee", "Block", "Time (UTC)"]);
        for (n, ((e, amount), fee)) in entries.iter().zip(&sent).zip(&fees).enumerate() {
            let payment = match (e.fields.status, direction(&e.fields, me)) {
                (_, "other") => format!("! Type {}", e.fields.tx_type),
                (0, "sent") => "✔ Sent".into(),
                (0, _) => "✔ Received".into(),
                (code, _) => format!("✗ Failed {code}"),
            };
            let time = output::utc(e.time_ms);
            table.add_row(vec![
                (n + 1).to_string(),
                payment,
                amount.clone(),
                fee.clone(),
                output::thousands(e.height),
                time.trim_end_matches(" UTC").to_string(),
            ]);
        }
        if let Some(column) = table.column_mut(4) {
            column.set_cell_alignment(CellAlignment::Right);
        }
        let rows: Vec<String> = table.lines().map(|l| format!("  {l}")).collect();
        blocks.push(rows.join("\n"));
        let to: Vec<String> = entries
            .iter()
            .enumerate()
            .map(|(n, e)| {
                let address = Address::from_hash(e.fields.recipient).encode();
                ui::field_address(&format!("{} To", n + 1), 4, &address, width)
            })
            .collect();
        blocks.push(to.join("\n"));
    }
    blocks.push(ui::note(
        ink,
        "Payments others sent to this wallet are not listed yet; your balance includes them.",
        width,
    ));
    blocks.join("\n\n")
}

/// H2: a transfer this account sent or received; anything else is shown as what it is.
fn direction(fields: &Fields, me: &Address) -> &'static str {
    if fields.tx_type != kestrel_protocol::tx::TRANSFER {
        "other"
    } else if fields.sender == *me.hash() {
        "sent"
    } else if fields.recipient == *me.hash() {
        "received"
    } else {
        "other"
    }
}

pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

#[cfg(test)]
#[path = "account_tests.rs"]
mod tests;
