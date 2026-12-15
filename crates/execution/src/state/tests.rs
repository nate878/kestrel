//! Tests for storage spec Q1, Q3 and Q5, and the fixtures `root_tests` shares.

use super::*;
use commonware_cryptography::Hasher as _;
use commonware_parallel::Sequential;
use commonware_runtime::{Runner as _, Storage as _, Supervisor as _, deterministic};
use commonware_storage::translator::EightCap;
use serde_json::{Value as Json, json};

pub(super) type Ctx = deterministic::Context;

pub(super) fn layout<T: OrderedTranslator + Default>(prefix: &str) -> Layout<T, Sequential> {
    Layout {
        prefix: prefix.into(),
        translator: T::default(),
        strategy: Sequential,
    }
}

pub(super) fn h(label: &str, i: u64) -> [u8; 32] {
    Sha256::hash(&[label.as_bytes(), &i.to_be_bytes()]).0
}

pub(super) fn key(i: u64) -> Key {
    Key::new(h("account", i))
}

/// A provisional 32-byte balance leaf (storage spec, provisional records).
pub(super) fn balance(i: u64) -> Value {
    h("balance", i).to_vec()
}

/// A provisional 1,408-byte key record, stored under a second 32-byte key.
pub(super) fn key_record(i: u64) -> Value {
    (0..44).flat_map(|j| h("key-record", i * 64 + j)).collect()
}

pub(super) fn key_record_key(i: u64) -> Key {
    Key::new(h("key-record-key", i))
}

/// The fixed genesis set of `vectors/state-genesis-root.json`.
pub(super) fn genesis() -> Changes {
    let mut c = Changes::new();
    for i in 0..4 {
        c.insert(key(i), Some(balance(i)));
    }
    c.insert(key_record_key(0), Some(key_record(0)));
    c
}

/// Block `n`'s changes: two balance updates, one new account, one key record, and from block 3
/// on, one delete. Deterministic, so every node executes the same blocks.
pub(super) fn block(n: u64) -> Changes {
    let mut c = Changes::new();
    c.insert(key(n % 4), Some(balance(1_000 + n)));
    c.insert(key((n + 1) % 4), Some(balance(2_000 + n)));
    c.insert(key(100 + n), Some(balance(3_000 + n)));
    c.insert(key_record_key(n), Some(key_record(n)));
    if n >= 3 {
        c.insert(key(100 + n - 3), None);
    }
    c
}

pub(super) const BLOCKS: u64 = 12;

/// Applies genesis and `BLOCKS` blocks, returning the root after each.
pub(super) async fn run_chain<T: OrderedTranslator, S: Strategy>(
    ctx: Ctx,
    layout: &Layout<T, S>,
    each: impl FnMut(u64) -> bool,
) -> Vec<Digest> {
    run_chain_n(ctx, layout, BLOCKS, each).await.0
}

/// Like [`run_chain`] over `blocks` blocks; also returns the lowest retained log location.
pub(super) async fn run_chain_n<T: OrderedTranslator, S: Strategy>(
    ctx: Ctx,
    layout: &Layout<T, S>,
    blocks: u64,
    mut each: impl FnMut(u64) -> bool,
) -> (Vec<Digest>, u64) {
    let mut state = State::create(ctx.child("node"), layout, &genesis())
        .await
        .unwrap();
    let mut roots = vec![state.root()];
    for n in 1..=blocks {
        let batch = state.stage(None, &block(n)).await.unwrap();
        state = state.apply(batch).await.unwrap();
        if each(n) {
            state = state.prune().await.unwrap();
        }
        roots.push(state.root());
    }
    (roots, *state.db.bounds().start)
}

pub(super) fn run<F, Fut>(f: F) -> Fut::Output
where
    F: FnOnce(Ctx) -> Fut,
    Fut: Future,
{
    deterministic::Runner::default().start(f)
}

// ---- Q1: one pinned instance ----

#[test]
fn qmdb_config_pinned() {
    // Each root-relevant parameter is in the ID.
    let base = PINNED.id();
    let mutations: [fn(&mut StorageParams); 36] = [
        |p| p.qmdb = "qmdb::current::ordered::fixed",
        |p| p.merkle_family = "merkle::mmb",
        |p| p.hasher = "Blake3",
        |p| p.qmdb_bagging = "ForwardFold",
        |p| p.chunk_bytes = 64,
        |p| p.key_bytes = 24,
        |p| p.value_min = 0,
        |p| p.value_max = 8_192,
        |p| p.floor_policy = "floor::Fixed",
        |p| p.commit_metadata = "some",
        |p| p.genesis = "applied op by op",
        |p| p.history_family = "merkle::mmb",
        |p| p.history_hasher = "Blake3",
        |p| p.history_bagging = "BackwardFold",
        |p| p.history_inactive_peaks = 1,
        |p| p.retained_blocks = "",
        |p| p.wal_entry = "",
        |p| p.archive_section = 1_024,
        |p| p.history_blob = 4_096,
        |p| p.state_section = 4_096,
        |p| p.store_page = 16_384,
        |p| p.history_page = 16_384,
        |p| p.state_page = 16_384,
        |p| p.compressed = true,
        |p| p.header_min = 250,
        |p| p.header_max = 2_048,
        |p| p.max_receipts = 402,
        |p| p.max_changes = 1_466,
        |p| p.header_version = 2,
        |p| p.receipt_bytes = 133,
        |p| p.max_entry_bytes = 1 << 20,
        |p| p.max_finalization = 315_628,
        |p| p.max_replay_blocks = 98,
        |p| p.boundary_record = "",
        |p| p.format_version = 5,
        |p| p.commonware = "2026.12.0",
    ];
    for (i, m) in mutations.iter().enumerate() {
        let mut p = PINNED.clone();
        m(&mut p);
        assert_ne!(p.id(), base, "parameter {i} is not in the ID");
    }
    // The archive's section is the spec's, and divides M2's pruning period (R3).
    assert_eq!(PINNED.archive_section, 1 << 16);
    assert!(crate::store::PRODUCTION_PRUNE_PERIOD.is_multiple_of(PINNED.archive_section));
    // F4: the history journal's blob and the state log's section hold 2¹⁶ items each, and the
    // staging marker's key bumped the format version (owner, 2026-12-12), and so did R3's
    // keeping V2's window, since an older directory may lack headers a V2 walk reads, and so did
    // the state sizes record (Y6.2), which an older directory lacks.
    assert_eq!(PINNED.history_blob, 1 << 16);
    assert_eq!(PINNED.state_section, 1 << 16);
    assert_eq!(PINNED.format_version, 4);

    // The fields are length-prefixed: moving bytes between neighbours changes the ID.
    let mut p = PINNED.clone();
    p.qmdb = "qmdb::current::ordered::variablemerkle::mmr";
    p.merkle_family = "";
    assert_ne!(p.id(), base);

    // The value bound is in the ID although it leaves the genesis root unchanged.
    run(|ctx| async move {
        let wide = State::init(
            ctx.child("wide"),
            &layout::<EightCap>("wide"),
            (RangeCfg::new(1..=8_192), ()),
        )
        .await
        .unwrap();
        let batch = wide.stage(None, &genesis()).await.unwrap();
        let wide = wide.apply(batch).await.unwrap();
        let pinned = State::create(
            ctx.child("pinned"),
            &layout::<EightCap>("pinned"),
            &genesis(),
        )
        .await
        .unwrap();
        assert_eq!(wide.root(), pinned.root());
    });
}

#[test]
fn config_id_mismatch_refuses_open() {
    run(|ctx| async move {
        let l = layout::<EightCap>("node");
        // A missing ID refuses, before CW creates any state partition.
        assert!(matches!(
            State::open(ctx.child("a"), &l).await,
            Err(Error::ConfigIdMissing)
        ));
        // Nor the configuration partition: a refused open creates nothing (network D2).
        for suffix in ["config", "merkle", "log", "grafted"] {
            let blobs = ctx
                .scan(&format!("node-state-{suffix}"))
                .await
                .unwrap_or_default();
            assert!(
                blobs.is_empty(),
                "state partition {suffix} created before the ID check"
            );
        }

        // A different ID refuses.
        let mut other = PINNED.clone();
        other.value_max = 8_192;
        config::write_id(ctx.child("b"), config_partition("node"), other.id())
            .await
            .unwrap();
        let r = State::open(ctx.child("c"), &l).await;
        assert!(
            matches!(r, Err(Error::ConfigIdMismatch { stored, expected }) if stored == other.id() && expected == PINNED.id()),
            "expected a mismatch, got {:?}",
            r.err()
        );

        // Creating over an existing ID refuses; opening with the right one succeeds.
        let l2 = layout::<EightCap>("node2");
        let s = State::create(ctx.child("d"), &l2, &genesis())
            .await
            .unwrap();
        let root = s.root();
        drop(s);
        assert!(matches!(
            State::create(ctx.child("e"), &l2, &genesis()).await,
            Err(Error::ConfigIdExists { .. })
        ));
        assert_eq!(State::open(ctx.child("f"), &l2).await.unwrap().root(), root);
    });
}

#[test]
fn value_bound_on_write() {
    run(|ctx| async move {
        let state = State::create(
            ctx.child("node"),
            &layout::<EightCap>("node"),
            &Changes::new(),
        )
        .await
        .unwrap();
        for len in [0, VALUE_MAX + 1] {
            let c = Changes::from([(key(1), Some(vec![7; len]))]);
            let r = state.stage(None, &c).await;
            assert!(
                matches!(r, Err(Error::ValueLength { len: l, .. }) if l == len),
                "{len}-byte value accepted: {:?}",
                r.err()
            );
        }
        let c = Changes::from([
            (key(1), Some(vec![7; VALUE_MIN])),
            (key(2), Some(vec![7; VALUE_MAX])),
        ]);
        state.stage(None, &c).await.unwrap();
        // A genesis set is checked the same way.
        let bad = Changes::from([(key(1), Some(Vec::new()))]);
        let r = State::create(ctx.child("g"), &layout::<EightCap>("g"), &bad).await;
        assert!(matches!(r, Err(Error::ValueLength { .. })));
    });
}

#[test]
fn value_bound_on_read() {
    run(|ctx| async move {
        // A log written past the bound (as a writer bug would) fails to open under the pinned codec.
        let l = layout::<EightCap>("node");
        config::write_id(ctx.child("id"), config_partition("node"), PINNED.id())
            .await
            .unwrap();
        let wide = State::init(ctx.child("w"), &l, (RangeCfg::new(1..=8_192), ()))
            .await
            .unwrap();
        let batch = wide.stage(None, &Changes::new()).await.unwrap();
        let mut batch_cw = wide.db.new_batch();
        drop(batch);
        batch_cw = batch_cw.write(key(1), Some(vec![1; VALUE_MAX + 1]));
        let merkleized = batch_cw.merkleize(&wide.db).await.unwrap();
        let wide = wide.apply(merkleized).await.unwrap();
        drop(wide);
        let r = State::open(ctx.child("o"), &l).await;
        let msg = match r {
            Err(Error::Qmdb { source, .. }) => source.to_string(),
            r => format!("oversized stored value accepted on read: {:?}", r.err()),
        };
        assert!(
            msg.contains("range") || msg.contains("codec") || msg.contains("Codec"),
            "{msg}"
        );
    });
}

// ---- Q3: unfinalized blocks are merkleized, never applied ----

#[test]
fn speculative_root_equals_applied_root() {
    run(|ctx| async move {
        let mut state = State::create(ctx.child("n"), &layout::<EightCap>("n"), &genesis())
            .await
            .unwrap();
        // Three unfinalized blocks, each chained on its parent's batch.
        let b1 = state.stage(None, &block(1)).await.unwrap();
        let b2 = state.stage(Some(&b1), &block(2)).await.unwrap();
        let b3 = state.stage(Some(&b2), &block(3)).await.unwrap();
        let speculative = [b1.root(), b2.root(), b3.root()];
        let reference = run_chain(ctx.child("ref"), &layout::<EightCap>("ref"), |_| false).await;
        assert_eq!(speculative, reference[1..4]);
        for (b, root) in [b1, b2, b3].into_iter().zip(speculative) {
            state = state.apply(b).await.unwrap();
            assert_eq!(state.root(), root);
        }
    });
}

#[test]
fn stale_sibling_batch_dropped() {
    run(|ctx| async move {
        let l = layout::<EightCap>("n");
        let state = State::create(ctx.child("n"), &l, &genesis()).await.unwrap();
        let a = state.stage(None, &block(1)).await.unwrap();
        let b = state.stage(None, &block(2)).await.unwrap();
        let b_child = b.new_batch::<Sha256>().write(key(9), Some(balance(9)));
        let state = state.apply(a).await.unwrap();
        let root = state.root();
        // The sibling's batch and its descendants are refused.
        assert!(matches!(
            state.stage(Some(&b), &block(3)).await,
            Err(Error::StaleBatch)
        ));
        assert!(b_child.merkleize(&state.db).await.is_err());
        assert!(matches!(state.apply(b).await, Err(Error::StaleBatch)));
        // Nothing of the sibling reached disk.
        assert_eq!(State::open(ctx.child("o"), &l).await.unwrap().root(), root);
    });
}

// ---- Q5: absence proofs, both forms ----

#[test]
fn absence_proofs_all_forms() {
    run(|ctx| async move {
        // Empty database: the Commit form.
        let state = State::create(ctx.child("n"), &layout::<EightCap>("n"), &Changes::new())
            .await
            .unwrap();
        let proof = state.prove_absent(&key(1)).await.unwrap();
        assert!(matches!(proof, ExclusionProof::Commit(..)));
        assert!(proof.verify::<Sha256>(&key(1), &state.root()));

        // One key: its own neighbour (cyclic span) proves every other key absent.
        let batch = state
            .stage(None, &Changes::from([(key(1), Some(balance(1)))]))
            .await
            .unwrap();
        let state = state.apply(batch).await.unwrap();
        let root = state.root();
        let proof = state.prove_absent(&key(2)).await.unwrap();
        assert!(matches!(proof, ExclusionProof::KeyValue(..)));
        assert!(proof.verify::<Sha256>(&key(2), &root));
        assert!(proof.verify::<Sha256>(&key(3), &root));
        assert!(!proof.verify::<Sha256>(&key(1), &root));
        assert!(matches!(
            state.prove_absent(&key(1)).await,
            Err(Error::Qmdb {
                source: QmdbError::KeyExists,
                ..
            })
        ));

        // Between neighbours, and present values with both record shapes.
        let batch = state.stage(None, &genesis()).await.unwrap();
        let state = state.apply(batch).await.unwrap();
        let root = state.root();
        let absent = key(50);
        let proof = state.prove_absent(&absent).await.unwrap();
        assert!(proof.verify::<Sha256>(&absent, &root));
        assert!(!proof.verify::<Sha256>(&absent, &scheme1(&root)));
        for (k, v) in [(key(0), balance(0)), (key_record_key(0), key_record(0))] {
            let (proof, value) = state.prove_present(&k).await.unwrap();
            assert_eq!(value, v);
            assert!(proof.verify::<Sha256, Encoding>(k.clone(), v.clone(), &root));
            let mut tampered = v.clone();
            tampered[0] ^= 1;
            assert!(!proof.verify::<Sha256, Encoding>(k.clone(), tampered, &root));
            assert!(!proof.verify::<Sha256, Encoding>(absent.clone(), v, &root));
        }
    });
}

// ---- Vector: genesis root and configuration ID ----

const VECTOR: &str = concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/vectors/state-genesis-root.json"
);

pub(super) fn genesis_vector() -> Json {
    run(|ctx| async move {
        let state = State::create(ctx.child("n"), &layout::<EightCap>("n"), &genesis())
            .await
            .unwrap();
        let set: Vec<Json> = genesis()
            .into_iter()
            .map(|(k, v)| json!({ "key": hex(k.as_ref()), "value": hex(&v.unwrap()) }))
            .collect();
        json!({
            "description": "storage spec Q1, Q2: the genesis set applied as one batch onto an empty scheme-1 database",
            "commonware": PINNED.commonware,
            "storage_config_id": hex(&PINNED.id()),
            "genesis": set,
            "qmdb_root": hex(&state.root().0),
            "state_root": hex(&scheme1(&state.root()).0),
        })
    })
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

#[test]
fn state_genesis_root_vector() {
    let stored: Json = serde_json::from_str(&std::fs::read_to_string(VECTOR).unwrap()).unwrap();
    assert_eq!(stored, genesis_vector());
}

#[test]
#[ignore = "regenerates vectors/state-genesis-root.json; only with a spec change"]
fn regenerate_vectors() {
    std::fs::write(
        VECTOR,
        serde_json::to_string_pretty(&genesis_vector()).unwrap() + "\n",
    )
    .unwrap();
}

/// A crash during `create` never leaves state that opens: the ID is written last, and `create`
/// refuses a database that already holds operations.
#[test]
fn interrupted_create_never_opens() {
    run(|ctx| async move {
        let l = layout::<EightCap>("node");
        // Crash after genesis is committed, before the ID is written.
        let state = State::init(ctx.child("a"), &l, value_codec())
            .await
            .unwrap();
        let batch = state.stage(None, &genesis()).await.unwrap();
        drop(state.apply(batch).await.unwrap());
        assert!(matches!(
            State::open(ctx.child("b"), &l).await,
            Err(Error::ConfigIdMissing)
        ));
        assert!(matches!(
            State::create(ctx.child("c"), &l, &genesis()).await,
            Err(Error::NotFresh)
        ));

        // A create that fails before genesis commits records no ID.
        let l3 = layout::<EightCap>("node3");
        let bad = Changes::from([(key(1), Some(Vec::new()))]);
        assert!(State::create(ctx.child("g"), &l3, &bad).await.is_err());
        assert!(matches!(
            State::open(ctx.child("h"), &l3).await,
            Err(Error::ConfigIdMissing)
        ));

        // Crash before genesis is committed: `create` starts over.
        let l2 = layout::<EightCap>("node2");
        drop(
            State::init(ctx.child("d"), &l2, value_codec())
                .await
                .unwrap(),
        );
        let s = State::create(ctx.child("e"), &l2, &genesis())
            .await
            .unwrap();
        let reference = State::create(ctx.child("f"), &layout::<EightCap>("r"), &genesis())
            .await
            .unwrap();
        assert_eq!(s.root(), reference.root());
    });
}

#[test]
fn open_leaves_a_partition_without_either_copy_unchanged() {
    run(|ctx| async move {
        let l = layout::<EightCap>("node");
        // The configuration partition exists but holds neither of CW's two copies.
        let partition = config_partition("node");
        ctx.open(&partition, b"stray").await.unwrap();
        assert!(matches!(
            State::open(ctx.child("open"), &l).await,
            Err(Error::ConfigIdMissing)
        ));
        let names = ctx.scan(&partition).await.unwrap();
        assert_eq!(names, vec![b"stray".to_vec()], "open created a copy");
    });
}
