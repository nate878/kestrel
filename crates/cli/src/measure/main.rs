//! `kestrel-measure` (M1 PR 10): one devnet node on the shipped node's own path, with what the
//! real-process measurement reads beside it. Built only with the `measure` feature, for
//! `scripts/measure.py`; never installed, and not part of `kestrel`.
//!
//! - `kestrel-measure node <DIR> <INDEX> <OUT>` starts node INDEX as `kestrel node start` does.
//!   It writes `OUT/node-<INDEX>.commits`, one line per committed block (its height, its header's
//!   time, and when this node had committed it, in ms since the Unix epoch), and every 10 s
//!   Commonware's and the node's metrics as `OUT/node-<INDEX>-<ms>.prom`.
//! - With `--txs` it also writes `OUT/node-<INDEX>.txs`, one line per committed transaction (its
//!   ID and its block's height), read back from its store.
//! - With `--sync`, a node that lost its store and marshal's data, but kept its signer record and
//!   vote journal, takes a peer's state first (decision 0053, D-5). `kestrel node start` never
//!   syncs (network D2): syncing over real networks is M2's. K1 runs
//!   before any store exists, so before a store's chain check: a wrong genesis file would retire
//!   the key. Test keys only.
//! - `kestrel-measure phrase <N>` prints the Nth test wallet's 24 words.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::Parser;
use commonware_parallel::Sequential;
use commonware_runtime::{Clock as _, Metrics as _, Runner as _, Spawner as _, Supervisor as _};
use commonware_runtime::{Handle, tokio};
use commonware_storage::translator::EightCap;
use futures::future::{self, Either};
use kestrel_crypto::kdf::Phrase;
use kestrel_node::config::{Devnet, Node};
use kestrel_node::run;
use kestrel_node::start::{self, Begin, Stop};
use kestrel_node::store::StoreTask;
use kestrel_protocol::genesis::chain_id;
use kestrel_protocol::header::Header;
use kestrel_protocol::receipts::Fields;
use kestrel_signer::{Record, Startup};

/// How often the committed tip is read. Blocks committed within one step get the same time.
const STEP: Duration = Duration::from_millis(5);
/// How often the metrics are written.
const METRICS_EVERY: Duration = Duration::from_secs(10);

#[derive(Parser)]
enum Cli {
    /// Run node <INDEX> of the devnet in <DIR>, writing its figures to <OUT>.
    Node {
        dir: PathBuf,
        index: usize,
        out: PathBuf,
        /// Take a peer's state first: this node lost its stores.
        #[arg(long)]
        sync: bool,
        /// Also list every committed transaction.
        #[arg(long)]
        txs: bool,
    },
    /// Print test wallet <N>'s words.
    Phrase { n: u64 },
}

fn main() -> ExitCode {
    let done = match Cli::parse() {
        Cli::Node {
            dir,
            index,
            out,
            sync,
            txs,
        } => node(&dir, index, out, sync, txs),
        Cli::Phrase { n } => phrase(n),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            let _ = writeln!(std::io::stderr(), "kestrel-measure: {e}");
            ExitCode::FAILURE
        }
    }
}

fn phrase(n: u64) -> Result<(), String> {
    let mut entropy = [0x6d; 32];
    entropy[..8].copy_from_slice(&n.to_be_bytes());
    let phrase = Phrase::from_entropy(&entropy).map_err(|e| format!("{e:?}"))?;
    writeln!(std::io::stdout(), "{}", phrase.as_str()).map_err(|e| e.to_string())
}

fn ms(at: SystemTime) -> u128 {
    at.duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis()
}

fn say(index: usize, what: &str) {
    let now = ms(SystemTime::now());
    let _ = writeln!(std::io::stdout(), "{now} node {index}: {what}");
}

fn node(dir: &Path, index: usize, out: PathBuf, sync: bool, txs: bool) -> Result<(), String> {
    kestrel_node::limits::raise_nofile().map_err(|e| e.to_string())?;
    let node = Devnet::load(dir, true)?.node(dir, index)?;
    let commits = open(&out.join(format!("node-{index}.commits")))?;
    let txs = txs
        .then(|| open(&out.join(format!("node-{index}.txs"))))
        .transpose()?;
    // The shipped node's runtime configuration (`kestrel node start`).
    let config = tokio::Config::new().with_storage_directory(&node.data);
    say(
        index,
        if sync {
            "starting, syncing"
        } else {
            "starting"
        },
    );
    let stop = tokio::Runner::new(config).start(|context| async move {
        if let Err(stop) = run::refuse_moved(&node.data, index) {
            return stop;
        }
        let metrics = metrics(&context, index, out);
        match start(&context, node, index, sync).await {
            Ok((node, running, key, links)) => {
                let store = running.store.clone();
                let blocks = context
                    .child("blocks")
                    .spawn(move |context| blocks(context, store, commits, txs));
                let serve = run::serve(context, node, running, key, links, |_| {});
                futures::pin_mut!(serve);
                match future::select(serve, future::select(blocks, metrics)).await {
                    Either::Left((stop, _)) => stop,
                    // Figures that cannot be read or written stop the node: a corrupt archive
                    // must never keep voting, and a run with gaps is no measurement.
                    Either::Right((figures, _)) => match figures.factor_first().0 {
                        Ok(stop) => stop,
                        Err(e) => Stop::Corrupt(format!("the figures: {e}")),
                    },
                }
            }
            Err(stop) => stop,
        }
    });
    Err(format!("node {index} stopped: {stop}"))
}

type Store = StoreTask<tokio::Context, EightCap, Sequential>;
type Started = (
    Node,
    start::Running<tokio::Context, EightCap, Sequential>,
    Box<kestrel_crypto::composite::CompositeSigningKey>,
    run::Links,
);

/// `run::run`'s start, or the syncing one. That one needs its networks before its stores, and the
/// handshake signs with the key K1 authorizes (handshake I2), so K1 runs first, on the same
/// record and genesis `start` then checks again.
async fn start(
    context: &tokio::Context,
    node: Node,
    index: usize,
    sync: bool,
) -> Result<Started, Stop> {
    let no_key = || Stop::Genesis("a devnet node votes, but K1 returned no key".into());
    let chain = chain_id(&node.genesis);
    if !sync {
        let config = run::config(&node, Begin::Genesis);
        let mut running = start::start(context.child("node"), config).await?;
        let key = running.key.take().ok_or_else(no_key)?;
        let links = run::connect(context, &node, &key, running.chain_id)?;
        return Ok((node, running, key, links));
    }
    let mut record = Record::open(context.child("k1").child("signer"))
        .await
        .map_err(Stop::Signer)?;
    let key = match record.start(chain.0, 0).await.map_err(Stop::Signer)? {
        Startup::Vote(key) => key,
        Startup::Unbound => return Err(Stop::Unbound),
        Startup::Retired(reason) => return Err(Stop::Retired(reason)),
    };
    drop(record);
    let links = run::connect(context, &node, &key, chain)?;
    let began = context.current();
    let config = run::config(&node, Begin::Sync(links.sync.fetch.clone()));
    let mut running = start::start(context.child("node"), config).await?;
    let took = context.current().duration_since(began).unwrap_or_default();
    let height = running.store.published().tip().header.height;
    say(
        index,
        &format!("synced to {height} in {} ms", took.as_millis()),
    );
    let key = running.key.take().ok_or_else(no_key)?;
    Ok((node, running, key, links))
}

/// Writes every metric of the process to `out` every [`METRICS_EVERY`], each file whole or not
/// at all. Returns only when one cannot be written.
fn metrics(context: &tokio::Context, index: usize, out: PathBuf) -> Handle<Stop> {
    context.child("figures").spawn(move |context| async move {
        loop {
            let now = context.current();
            let file = out.join(format!("node-{index}-{}.prom", ms(now)));
            let part = file.with_extension("part");
            let wrote = std::fs::write(&part, context.encode());
            if let Err(e) = wrote.and_then(|()| std::fs::rename(&part, &file)) {
                return Stop::Corrupt(format!("cannot write {}: {e}", file.display()));
            }
            context.sleep(METRICS_EVERY).await;
        }
    })
}

/// Writes each block this node commits, as it commits it, and (with `txs`) its transactions,
/// which reach their file before the block's own line. No height is left out. Returns only when a
/// block cannot be read back or a line cannot be written.
async fn blocks(
    context: tokio::Context,
    store: Store,
    mut commits: std::fs::File,
    mut txs: Option<std::fs::File>,
) -> Stop {
    let published = store.published();
    let mut last = published.tip().header.height;
    loop {
        context.sleep(STEP).await;
        let tip: Header = published.tip().header;
        let now = ms(context.current());
        if tip.height <= last {
            continue;
        }
        for height in last + 1..=tip.height {
            let (mut time, mut ids) = (tip.timestamp_ms, Vec::new());
            // The tip's own time is at hand; the rest is read back.
            if height < tip.height || txs.is_some() {
                (time, ids) = match committed(&store, height).await {
                    Ok(Some(block)) => block,
                    // The store has stopped, and `serve` returns why.
                    Ok(None) => return future::pending().await,
                    Err(e) => return Stop::Corrupt(format!("committed block {height}: {e}")),
                };
            }
            let listed = txs.as_mut().map_or(Ok(()), |txs| {
                let id = |id: &[u8; 32]| format!("{} {height}\n", kestrel_node::config::hex(id));
                append(txs, &ids.iter().map(id).collect::<String>())
            });
            let line = format!("{height} {time} {now}\n");
            if let Err(e) = listed.and_then(|()| append(&mut commits, &line)) {
                return Stop::Corrupt(format!("cannot write the figures: {e}"));
            }
        }
        last = tip.height;
    }
}

/// The committed block at `height`: its header's time and its transactions' IDs, or `None` once
/// the store has stopped.
async fn committed(store: &Store, height: u64) -> Result<Option<(u64, Vec<[u8; 32]>)>, String> {
    let shared = store.shared();
    let slot = shared.read().await;
    let Some(store) = slot.as_ref() else {
        return Ok(None);
    };
    let retained = store.retained(height).await.map_err(|e| e.to_string())?;
    let retained = retained.ok_or("not in the archive")?;
    let header = Header::decode(&retained.header).map_err(|e| format!("its header: {e:?}"))?;
    retained
        .receipts
        .iter()
        .map(|receipt| Fields::decode(receipt).map(|fields| fields.tx_id))
        .collect::<Option<Vec<_>>>()
        .map(|ids| Some((header.timestamp_ms, ids)))
        .ok_or_else(|| "a receipt does not decode".into())
}

/// Opens a figures file, which a restarted node carries on.
fn open(path: &Path) -> Result<std::fs::File, String> {
    std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(path)
        .map_err(|e| format!("cannot open {}: {e}", path.display()))
}

/// Adds `lines` to `file` at once, with nothing left in a buffer.
fn append(file: &mut std::fs::File, lines: &str) -> std::io::Result<()> {
    file.write_all(lines.as_bytes())
}
