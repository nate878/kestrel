//! Protocol spec P5's full vector (M1 PR 2e): a 512-account genesis, its chain ID, the genesis
//! header the store creates, the genesis coding commitment, a valid first child with one
//! transfer, and one rejection per P5 item. Every deterministic part is derived again and
//! compared; the child's signature is hedged, so the child is checked by certifying its stored
//! bytes.

use super::real_tests::{bytes, child_in, created, genesis, genesis_block, transfer};
use super::testing::{TestStore, layout};
use crate::ledger::validity::Chain;
use crate::ledger::validity_tests::leader;
use commonware_codec::Encode as _;
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_runtime::{Runner as _, Supervisor as _, deterministic};
use kestrel_consensus::context::canonical_context;
use kestrel_consensus::finalization::{AnyBlock, CodedCommitment};
use kestrel_consensus::genesis::genesis_commitment;
use kestrel_consensus::key::ValidatorKey;
use kestrel_crypto::address::Address;
use kestrel_crypto::context::Suite;
use kestrel_protocol::block::Block;
use kestrel_protocol::block::tx_root;
use kestrel_protocol::genesis::{ACCOUNTS_MAX, Genesis, GenesisAccount, chain_id};
use serde_json::{Value as Json, json};

const VECTOR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/vectors/protocol-genesis-full.json"
);
/// The record's head and one member's bytes (protocol spec, Genesis).
const RECORD_HEAD: usize = 19;
const MEMBER_BYTES: usize = 1_354;

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

fn unhex(s: &str) -> Vec<u8> {
    (0..s.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&s[i..i + 2], 16).unwrap())
        .collect()
}

/// The test genesis (four members, wallet 0 funded) filled to `ACCOUNTS_MAX` accounts.
fn full_genesis() -> Genesis {
    let mut g = genesis();
    let mut i = 0u64;
    while g.accounts.len() < ACCOUNTS_MAX {
        let hash = Sha256::hash(&[b"bulk".as_slice(), &i.to_be_bytes()]).0;
        g.accounts.push(GenesisAccount {
            address: Address::from_hash(hash),
            balance: 1,
            keys: None,
        });
        i += 1;
    }
    g.accounts
        .sort_by(|a, b| a.address.hash().cmp(b.address.hash()));
    g
}

fn first_member(g: &Genesis) -> ValidatorKey {
    ValidatorKey::from_bytes(&g.members().unwrap()[0].public_key).unwrap()
}

/// The context of the block at view 1 on genesis: its leader, and genesis's commitment as its
/// parent, as Commonware's coded marshal checks it.
fn first_context(g: &Genesis, commitment: CodedCommitment) -> Vec<u8> {
    Context {
        round: Round::new(Epoch::zero(), View::new(1)),
        leader: leader(g, 1),
        parent: (View::zero(), commitment),
    }
    .encode()
    .to_vec()
}

/// One genesis body per P5 item that fails it, each a change to the small test genesis.
fn rejections() -> Vec<(&'static str, Vec<u8>)> {
    let small = genesis();
    let changed = |f: &dyn Fn(&mut Genesis)| {
        let mut g = small.clone();
        f(&mut g);
        g.encode()
    };
    let in_record = |at: usize, value: &[u8]| {
        let mut g = small.clone();
        g.committee_record[at..at + value.len()].copy_from_slice(value);
        g.encode()
    };
    let mut swapped = small.clone();
    let (a, b) = (RECORD_HEAD, RECORD_HEAD + MEMBER_BYTES);
    let first: Vec<u8> = swapped.committee_record[a..b].to_vec();
    let second: Vec<u8> = swapped.committee_record[b..b + MEMBER_BYTES].to_vec();
    swapped.committee_record[a..b].copy_from_slice(&second);
    swapped.committee_record[b..b + MEMBER_BYTES].copy_from_slice(&first);
    vec![
        ("accounts-out-of-order", changed(&|g| g.accounts.swap(0, 1))),
        (
            "balances-overflow",
            changed(&|g| {
                g.accounts[0].balance = u64::MAX;
                g.accounts[1].balance = 1;
            }),
        ),
        (
            "keys-not-account",
            changed(&|g| {
                let keyed = g.accounts.iter_mut().find(|a| a.keys.is_some()).unwrap();
                keyed.keys.as_mut().unwrap().recovery[0] ^= 1;
            }),
        ),
        ("record-epoch-not-0", in_record(1, &1u64.to_be_bytes())),
        ("activation-height-not-1", in_record(9, &2u64.to_be_bytes())),
        ("committee-keys-not-ascending", swapped.encode()),
        (
            "committee-not-3f-plus-1",
            crate::genesis_tests::genesis(5, Suite::Composite.id()).encode(),
        ),
        (
            "payouts-cut-short",
            // The body cut 16 bytes into the payouts, which follow the record.
            small.encode()[..1 + 5 * 8 + small.committee_record.len() + 16].to_vec(),
        ),
        (
            "epoch-length-not-2^63",
            changed(&|g| g.epoch_length = 1 << 62),
        ),
    ]
}

/// `Store::create`'s refusal of `body`.
async fn refusal(ctx: &deterministic::Context, name: &'static str, body: &[u8]) -> String {
    // Metric labels and partition names take only [a-zA-Z0-9_].
    let label: &'static str = Box::leak(name.replace(['-', '^'], "_").into_boxed_str());
    match TestStore::create(ctx.child(label), &layout(label), body).await {
        Ok(_) => unreachable!("{name} was accepted"),
        Err(e) => format!("{e:?}"),
    }
}

fn vector() -> Json {
    deterministic::Runner::default().start(|ctx| async move {
        let g = full_genesis();
        let body = g.encode();
        let chain = Chain::of(&body).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        let commitment: CodedCommitment =
            genesis_commitment::<AnyBlock>(genesis.digest(), &first_member(&g));
        let tx = transfer(&chain, genesis.digest(), 0);
        let at = (&genesis.header, genesis.header.timestamp_ms + 250);
        let context = first_context(&g, commitment);
        let first = child_in(&store, &chain, at, context, vec![tx.clone()]).await;
        let mut with_tx = genesis.clone();
        with_tx.txs = vec![tx.clone()];
        let (store, verdict) = store.certify(&chain, &bytes(&with_tx), &[]).await.unwrap();
        let mut with_root = with_tx.clone();
        with_root.header.tx_root = tx_root(&with_root.txs);
        let (_, rooted) = store.certify(&chain, &bytes(&with_root), &[]).await.unwrap();
        let mut rejected = Vec::new();
        for (name, bad) in rejections() {
            let error = refusal(&ctx, name, &bad).await;
            rejected.push(json!({ "name": name, "genesis": hex(&bad), "error": error }));
        }
        json!({
            "description": "Protocol spec P5, the full genesis: a genesis body with ACCOUNTS_MAX \
                (512) accounts, its chain_id, the genesis header the store creates from it, and \
                its coding commitment (kestrel_consensus::genesis: the genesis digest twice, the \
                fixed genesis context's hash with the committee's first member as leader, one \
                data and one extra shard). first_child is a valid block at height 1 with one \
                transfer naming genesis as recent, under a context whose parent is genesis's coding \
                commitment; its signature is hedged, so a regenerated file \
                has other bytes. Then one rejection per P5 item, each a change to the small test \
                genesis refused by Store::create, and a genesis block with a transaction, refused \
                by certification: under genesis's header as it is (its tx_root no longer matches), and with \
                the header's tx_root recomputed (another height-0 block than the committed one).",
            "genesis": hex(&body),
            "chain_id": hex(&chain_id(&body).0),
            "genesis_header": hex(&genesis.header.encode()),
            "genesis_digest": hex(&genesis.digest().0),
            "coding_commitment": hex(commitment.as_ref()),
            "first_child": {
                "block": hex(&bytes(&first)),
                "digest": hex(&first.digest().0),
                "tx_id": hex(&tx.id()),
            },
            "rejected": rejected,
            "genesis_with_a_transaction": {
                "block": hex(&bytes(&with_tx)),
                "error": format!("{:?}", verdict.unwrap_err()),
            },
            "genesis_with_a_transaction_and_its_root": {
                "block": hex(&bytes(&with_root)),
                "error": format!("{:?}", rooted.unwrap_err()),
            },
        })
    })
}

/// The stored vector: every deterministic part as derived now, the first child certifies on
/// the genesis store under its stored digest, and every rejection is refused with its error.
#[test]
fn genesis_vector_matches() {
    let stored: Json = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
    deterministic::Runner::default().start(|ctx| async move {
        let g = full_genesis();
        let body = g.encode();
        assert_eq!(g.accounts.len(), ACCOUNTS_MAX);
        assert_eq!(stored["genesis"], hex(&body));
        assert_eq!(stored["chain_id"], hex(&chain_id(&body).0));
        let chain = Chain::of(&body).unwrap();
        let store = created(&ctx, "node", &g).await;
        let genesis = genesis_block(&store).await;
        assert_eq!(stored["genesis_header"], hex(&genesis.header.encode()));
        assert_eq!(stored["genesis_digest"], hex(&genesis.digest().0));
        let commitment: CodedCommitment =
            genesis_commitment::<AnyBlock>(genesis.digest(), &first_member(&g));
        assert_eq!(stored["coding_commitment"], hex(commitment.as_ref()));

        let child = unhex(stored["first_child"]["block"].as_str().unwrap());
        let decoded = Block::decode(&child).unwrap();
        assert_eq!(decoded.txs.len(), 1);
        // The child names genesis by its whole coding commitment, as CW's coded marshal checks.
        let context = canonical_context::<CodedCommitment>(&decoded.context).unwrap();
        assert_eq!(context.parent, (View::zero(), commitment));
        assert_eq!(decoded.context, first_context(&g, commitment));
        assert_eq!(stored["first_child"]["tx_id"], hex(&decoded.txs[0].id()));
        let (store, verdict) = store.certify(&chain, &child, &[]).await.unwrap();
        assert_eq!(stored["first_child"]["digest"], hex(&verdict.unwrap().0));

        // Both are genesis's header with one transfer: as it is, and with its tx_root
        // recomputed.
        let mut store = store;
        for (key, rooted) in [
            ("genesis_with_a_transaction", false),
            ("genesis_with_a_transaction_and_its_root", true),
        ] {
            let entry = &stored[key];
            let bad = unhex(entry["block"].as_str().unwrap());
            let block = Block::decode(&bad).unwrap();
            assert_eq!(block.txs.len(), 1, "{key}");
            let mut header = genesis.header;
            if rooted {
                header.tx_root = tx_root(&block.txs);
            }
            assert_eq!(block.header, header, "{key}");
            let (s, verdict) = store.certify(&chain, &bad, &[]).await.unwrap();
            store = s;
            assert_eq!(
                entry["error"],
                format!("{:?}", verdict.unwrap_err()),
                "{key}"
            );
        }

        let rejected = stored["rejected"].as_array().unwrap();
        let expected = rejections();
        assert_eq!(rejected.len(), expected.len());
        for (entry, (name, bad)) in rejected.iter().zip(expected) {
            assert_eq!(entry["name"], name);
            assert_eq!(entry["genesis"], hex(&bad));
            assert_eq!(entry["error"], refusal(&ctx, name, &bad).await, "{name}");
        }
    });
}

#[test]
#[ignore = "regenerates vectors/protocol-genesis-full.json; run only with a spec change"]
fn regenerate_vector() {
    std::fs::write(
        VECTOR,
        serde_json::to_string_pretty(&vector()).unwrap() + "\n",
    )
    .unwrap();
}
