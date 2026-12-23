//! `kestrel-measure` (M1 PR 10): one devnet node on the shipped node's own path, with what the
//! real-process measurement reads beside it. Built only with the `measure` feature, for
//! `scripts/measure.py`; never installed, and not part of `kestrel`.
//!
//! - `kestrel-measure node <DIR> <INDEX> <OUT>` starts node INDEX as `kestrel node start` does.
//!   It writes `OUT/node-<INDEX>.commits`, one line per committed block (its height, its header's
//!   time, and when this node had committed it, in ms since the Unix epoch), and every 10 s
//!   Commonware's and the node's metrics as `OUT/node-<INDEX>-<ms>.prom`.
//! - With `--sync`, a node that lost its store and marshal's data, but kept its signer record and
//!   vote journal, takes a peer's state first (decision 0053, D-5). `kestrel node start` never
//!   syncs (network D2): syncing over real networks is M2's. This is test keys only.
//! - `kestrel-measure phrase <N>` prints the Nth test wallet's 24 words.

use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use clap::Parser;
use commonware_runtime::{Clock as _, Metrics as _, Runner as _, Spawner as _, Supervisor as _};
use commonware_runtime::{Handle, tokio};
use kestrel_crypto::kdf::Phrase;
use kestrel_node::config::{Devnet, Node};
use kestrel_node::run::{self, REPORT_EVERY};
use kestrel_node::start::{self, Begin, Stop};
use kestrel_protocol::genesis::chain_id;
use kestrel_protocol::header::Header;
use kestrel_signer::{Record, Startup};

/// How often the committed tip is read: blocks are at least 50 ms apart (BP1), so none is
/// missed unless this node commits two within one step, which the height gap then shows.
const STEP: Duration = Duration::from_millis(5);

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
        } => node(&dir, index, out, sync),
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

fn node(dir: &Path, index: usize, out: PathBuf, sync: bool) -> Result<(), String> {
    kestrel_node::limits::raise_nofile().map_err(|e| e.to_string())?;
    let node = Devnet::load(dir, true)?.node(dir, index)?;
    let commits = Mutex::new(Commits::create(&out.join(format!("node-{index}.commits")))?);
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
        let _metrics = metrics(&context, index, out);
        let report = move |tip: &Header| {
            if let Ok(mut commits) = commits.lock() {
                commits.seen(tip);
            }
        };
        match start(&context, node, index, sync).await {
            Ok((node, running, key, links)) => {
                run::serve(context, node, running, key, links, STEP, report).await
            }
            Err(stop) => stop,
        }
    });
    Err(format!("node {index} stopped: {stop}"))
}

type Started = (
    Node,
    start::Running<
        tokio::Context,
        commonware_storage::translator::EightCap,
        commonware_parallel::Sequential,
    >,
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

/// Writes every metric of the process to `out` every [`REPORT_EVERY`].
fn metrics(context: &tokio::Context, index: usize, out: PathBuf) -> Handle<()> {
    context.child("figures").spawn(move |context| async move {
        loop {
            let now = context.current();
            let file = out.join(format!("node-{index}-{}.prom", ms(now)));
            if let Err(e) = std::fs::write(&file, context.encode()) {
                say(index, &format!("cannot write {}: {e}", file.display()));
            }
            context.sleep(REPORT_EVERY).await;
        }
    })
}

/// The committed blocks' file.
struct Commits {
    file: std::io::BufWriter<std::fs::File>,
    last: u64,
    flushed: u128,
}

impl Commits {
    fn create(path: &Path) -> Result<Self, String> {
        let file = std::fs::OpenOptions::new()
            .create(true)
            .append(true)
            .open(path)
            .map_err(|e| format!("cannot open {}: {e}", path.display()))?;
        Ok(Self {
            file: std::io::BufWriter::new(file),
            last: 0,
            flushed: 0,
        })
    }

    fn seen(&mut self, tip: &Header) {
        let now = ms(SystemTime::now());
        if tip.height > self.last {
            self.last = tip.height;
            let _ = writeln!(self.file, "{} {} {now}", tip.height, tip.timestamp_ms);
        }
        if now >= self.flushed + 1_000 {
            self.flushed = now;
            let _ = self.file.flush();
        }
    }
}
