//! Decision 0042's measurement: the store writer's work per block on real files, optimized.
//! It times the leader's build (one ledger run, decision 0038's D-3 as amended), another
//! member's certification, and delivery's commit with its syncs, for full blocks (as many
//! minimum-size transfers as fit, each with its signature checked) and for empty ones.
//!
//! Run by hand, never in CI:
//! `TMPDIR=/dev/shm CARGO_PROFILE_DEV_OPT_LEVEL=3 cargo nextest run -p kestrel-sim --run-ignored only
//! --no-capture writer_work` for the in-RAM figures, then with `TMPDIR` on the drive for the commit
//! syncs' cost on one consumer SSD (a labelled observation, not a pass bar). That is the dev profile
//! with the workspace's crates at opt-level 3 and, through the root `Cargo.toml`'s package
//! overrides, the dependencies and `kestrel-crypto` at opt-level 2. Not `--release`: the crypto
//! crate's test-only vote feature refuses it.

use std::time::{Duration, Instant};

use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Supervisor as _, tokio};
use commonware_storage::translator::EightCap;
use kestrel_crypto::address::{Address, fingerprint};
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, SIGNATURE_LEN};
use kestrel_crypto::context::{CompositeContext, CompositeRole};
use kestrel_crypto::slh::{SlhPurpose, SlhSigningKey};
use kestrel_execution::ledger::validity::Chain;
use kestrel_execution::store::Store;
use kestrel_execution::store::testing_chain::{context, genesis, leader};
use kestrel_protocol::block::{Block, MAX_TXS};
use kestrel_protocol::genesis::GenesisAccount;
use kestrel_protocol::header::HeaderM1;
use kestrel_protocol::tx::{Keys, Transaction, Transfer};

use super::{TempDir, layout};

type Measured = Store<tokio::Context, EightCap, Sequential>;

/// Blocks timed in each case.
const BLOCKS: u64 = 5;
/// Members in the committee whose average view the busy share is judged for.
const N: u64 = 7;
/// The block interval under load (STATUS: about 0.3 s when busy).
const VIEW: Duration = Duration::from_millis(300);

pub(super) struct Times {
    pub build: Duration,
    pub certify: Duration,
    pub deliver: Duration,
    pub txs: usize,
}

fn mean(xs: &[Duration]) -> Duration {
    xs.iter().sum::<Duration>() / u32::try_from(xs.len()).unwrap_or(1)
}

/// `BLOCKS` blocks on genesis, each holding one transfer from every wallet (none when
/// `empty`): the leader builds, another store certifies, and both deliver.
pub(super) fn run_case(empty: bool) -> Times {
    let dir = TempDir::new(if empty { "writer-empty" } else { "writer-full" });
    dir.runner().start(|ctx| async move {
        let recovery = SlhSigningKey::from_seed(&[9; 48], SlhPurpose::AccountRecovery).public_key();
        let wallets: Vec<CompositeSigningKey> = (0..MAX_TXS as u32)
            .map(|i| {
                let mut seed = [0x5a; 64];
                seed[..4].copy_from_slice(&i.to_be_bytes());
                CompositeSigningKey::from_bytes(&seed, CompositePurpose::AccountSpending).unwrap()
            })
            .collect();
        let mut g = genesis(4, 1);
        for key in &wallets {
            g.accounts.push(GenesisAccount {
                address: Address::wallet_account(&key.public_key(), &recovery),
                balance: 1_000_000_000_000,
                keys: Some(Keys {
                    public_key: *key.public_key().as_bytes(),
                    recovery: fingerprint(&recovery),
                }),
            });
        }
        g.accounts
            .sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
        let chain = Chain::of(&g.encode()).unwrap();
        let mut leader_store =
            Measured::create(ctx.child("leader"), &layout("leader"), &g.encode())
                .await
                .unwrap();
        let mut verifier =
            Measured::create(ctx.child("verifier"), &layout("verifier"), &g.encode())
                .await
                .unwrap();
        let retained = leader_store.retained(0).await.unwrap().unwrap();
        let genesis_header = HeaderM1::decode(&retained.header).unwrap();
        let mut parent = genesis_header;
        let (mut builds, mut certifies, mut delivers, mut txs) = (vec![], vec![], vec![], 0);
        for view in 1..=BLOCKS {
            let pool: Vec<Transaction> = if empty {
                Vec::new()
            } else {
                wallets
                    .iter()
                    .map(|key| {
                        let mut tx = Transaction {
                            chain_id: chain.params().chain_id,
                            sender: Address::wallet_account(&key.public_key(), &recovery),
                            nonce: view - 1,
                            recent: genesis_header.digest(),
                            max_fee_per_byte: chain.params().fee_per_byte,
                            tip: 0,
                            keys: None,
                            transfer: Transfer {
                                recipient: Address::from_hash([0x77; 32]),
                                amount: 1,
                                reference: 0,
                            },
                            signature: [0; SIGNATURE_LEN],
                        };
                        let signing = CompositeContext::new(CompositeRole::Tx, &tx.chain_id);
                        tx.signature = key.sign(&signing, &tx.message()).unwrap();
                        tx
                    })
                    .collect()
            };
            let bytes = context(view, &leader(&g, view), &parent.digest());
            let at = parent.timestamp_ms + 300;
            let start = Instant::now();
            let built;
            (leader_store, built) = leader_store
                .build(&chain, &parent.digest(), &bytes, at, &pool)
                .await
                .unwrap();
            builds.push(start.elapsed());
            let built = built.unwrap();
            txs = Block::decode(&built).unwrap().txs.len();
            let start = Instant::now();
            let verdict;
            (verifier, verdict) = verifier.certify(&chain, &built, &[]).await.unwrap();
            certifies.push(start.elapsed());
            verdict.unwrap();
            let start = Instant::now();
            let delivered;
            (verifier, delivered) = verifier.deliver(&chain, &built).await.unwrap();
            delivers.push(start.elapsed());
            delivered.unwrap();
            let delivered;
            (leader_store, delivered) = leader_store.deliver(&chain, &built).await.unwrap();
            delivered.unwrap();
            parent = Block::decode(&built).unwrap().header;
        }
        Times {
            build: mean(&builds),
            certify: mean(&certifies),
            deliver: mean(&delivers),
            txs,
        }
    })
}

#[test]
#[ignore = "a measurement: run by hand, optimized as the module says (decision 0042)"]
fn writer_work_per_block() {
    let dir = std::env::temp_dir();
    println!("files under {}", dir.display());
    println!(
        "| block | txs | build ms | certify ms | deliver ms | writer per view ms | busy at {} ms |",
        VIEW.as_millis()
    );
    println!("| --- | ---: | ---: | ---: | ---: | ---: | ---: |");
    for (name, empty) in [("empty", true), ("full", false)] {
        let t = run_case(empty);
        // An average member: it builds one view in N and certifies the rest, and commits one
        // block a view.
        let per_view = (t.build + t.certify * u32::try_from(N - 1).unwrap())
            / u32::try_from(N).unwrap()
            + t.deliver;
        let busy = per_view.as_secs_f64() / VIEW.as_secs_f64() * 100.0;
        println!(
            "| {name} | {} | {:.1} | {:.1} | {:.1} | {:.1} | {busy:.0}% |",
            t.txs,
            t.build.as_secs_f64() * 1e3,
            t.certify.as_secs_f64() * 1e3,
            t.deliver.as_secs_f64() * 1e3,
            per_view.as_secs_f64() * 1e3,
        );
    }
}
