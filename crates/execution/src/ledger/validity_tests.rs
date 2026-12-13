//! BV1's header and context items, one refusal each, and V2's window (execution spec).

use super::validity::{BlockReject, Chain, bind, check};
use crate::genesis::{self, header as genesis_header};
use commonware_codec::Encode as _;
use commonware_coding::Config as CodingConfig;
use commonware_consensus::simplex::types::Context;
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::sha256::Digest;
use commonware_utils::NZU16;
use kestrel_consensus::{
    context::ContextReject, finalization::CodedCommitment, key::ValidatorKey, leader::Schedule,
};
use kestrel_crypto::context::Suite;
use kestrel_protocol::{
    block::{Block, context_digest, tx_root},
    genesis::Genesis,
    header::HeaderM1,
};

fn d(b: u8) -> Digest {
    Digest::from([b; 32])
}

/// The context bytes of a block at `view` on `parent`, led by `leader`.
pub(crate) fn context(view: u64, leader: &ValidatorKey, parent: &Digest) -> Vec<u8> {
    let config = CodingConfig {
        minimum_shards: NZU16!(1),
        extra_shards: NZU16!(1),
    };
    Context {
        round: Round::new(Epoch::zero(), View::new(view)),
        leader: leader.clone(),
        parent: (
            View::new(view - 1),
            CodedCommitment::from((*parent, d(0xa1), d(0xa2), config)),
        ),
    }
    .encode()
    .to_vec()
}

/// The pinned leader of `view` in epoch 0.
pub(crate) fn leader(genesis: &Genesis, view: u64) -> ValidatorKey {
    let committee = genesis::admit(genesis).unwrap();
    let schedule = Schedule::new(committee.committee());
    schedule
        .leader(Round::new(Epoch::zero(), View::new(view)))
        .unwrap()
        .clone()
}

/// A block at `view` on `parent` with no transactions: every BV1 item holds except its roots,
/// which `check` does not read.
fn child(genesis: &Genesis, parent: &HeaderM1, view: u64) -> Block {
    let context = context(view, &leader(genesis, view), &parent.digest());
    Block {
        header: HeaderM1 {
            chain_id: Chain::of(&genesis.encode()).unwrap().params().chain_id,
            height: parent.height + 1,
            epoch: 0,
            timestamp_ms: parent.timestamp_ms + 50,
            parent: parent.digest(),
            tx_root: tx_root(&[]),
            receipts_root: d(1),
            state_root: d(2),
            history_root: d(3),
            next_committee: d(0),
            context_digest: context_digest(&context),
        },
        context,
        txs: Vec::new(),
    }
}

/// A valid block binds, passes and names the leader's payout; each BV1 item changed alone is
/// refused for that item, and so is a block whose parent is another chain's. Genesis binds only
/// with no context bytes (protocol, Block).
#[test]
fn block_validity() {
    let g = crate::genesis_tests::genesis(4, Suite::Composite.id());
    let chain = Chain::of(&g.encode()).unwrap();
    let parent = genesis_header(&g, d(4), d(5));
    let good = child(&g, &parent, 1);
    let members = g.members().unwrap();
    let led = members
        .iter()
        .position(|m| ValidatorKey::from_bytes(&m.public_key).unwrap() == leader(&g, 1))
        .unwrap();
    let verdict = |b: &Block| bind(&chain, b).and_then(|()| check(&chain, b, &parent));
    assert_eq!(verdict(&good).unwrap(), g.payouts[led]);
    let mut genesis = Block {
        header: parent,
        context: Vec::new(),
        txs: Vec::new(),
    };
    assert!(bind(&chain, &genesis).is_ok());
    genesis.context = vec![7];
    assert!(matches!(
        bind(&chain, &genesis),
        Err(BlockReject::ContextDigest)
    ));
    let mut foreign = parent;
    foreign.chain_id.0[0] ^= 1;
    let on_foreign = child(&g, &foreign, 1);
    assert!(matches!(
        bind(&chain, &on_foreign).and_then(|()| check(&chain, &on_foreign, &foreign)),
        Err(BlockReject::ChainId)
    ));

    let other = (2..)
        .map(|view| leader(&g, view))
        .find(|k| *k != leader(&g, 1))
        .unwrap();
    type Mutation = fn(&mut Block, &HeaderM1, &ValidatorKey);
    let cases: [(&str, Mutation); 10] = [
        ("chain", |b, _, _| b.header.chain_id.0[0] ^= 1),
        ("height", |b, _, _| b.header.height += 1),
        ("epoch", |b, _, _| b.header.epoch = 1),
        ("timestamp", |b, p, _| {
            b.header.timestamp_ms = p.timestamp_ms + 49
        }),
        ("parent", |b, _, _| b.header.parent = d(9)),
        ("next", |b, _, _| b.header.next_committee = d(9)),
        ("context digest", |b, _, _| b.header.context_digest = d(9)),
        ("leader", |b, p, other| {
            b.context = context(1, other, &p.digest());
            b.header.context_digest = context_digest(&b.context);
        }),
        ("context parent", |b, _, _| {
            b.context = context(1, &leader_of_view_1(b), &d(9));
            b.header.context_digest = context_digest(&b.context);
        }),
        ("tx root", |b, _, _| b.header.tx_root = d(9)),
    ];
    for (what, mutate) in cases {
        let mut block = good.clone();
        mutate(&mut block, &parent, &other);
        let verdict = verdict(&block);
        let ok = matches!(
            (what, &verdict),
            ("chain", Err(BlockReject::ChainId))
                | ("height", Err(BlockReject::Height))
                | ("epoch", Err(BlockReject::Epoch))
                | ("timestamp", Err(BlockReject::Timestamp))
                | ("parent", Err(BlockReject::Parent))
                | ("next", Err(BlockReject::NextCommittee))
                | ("context digest", Err(BlockReject::ContextDigest))
                | ("leader", Err(BlockReject::Context(ContextReject::Leader)))
                | (
                    "context parent",
                    Err(BlockReject::Context(ContextReject::Parent))
                )
                | ("tx root", Err(BlockReject::TxRoot))
        );
        assert!(ok, "{what}: {verdict:?}");
    }
}

/// The leader named in a block's context bytes.
fn leader_of_view_1(b: &Block) -> ValidatorKey {
    kestrel_consensus::context::canonical_context::<CodedCommitment>(&b.context)
        .unwrap()
        .leader
}

/// `Chain::of` reads the genesis body's bytes (P5), so every member has exactly one payout: its
/// chain ID is those bytes' hash, each leader over a full rotation gets its record's payout, and
/// a body with a member's payout missing does not decode, so no chain is built from it.
#[test]
fn chain_of_decodes_genesis_bytes() {
    let g = crate::genesis_tests::genesis(4, Suite::Composite.id());
    let chain = Chain::of(&g.encode()).unwrap();
    assert_eq!(
        chain.params().chain_id,
        kestrel_protocol::genesis::chain_id(&g.encode())
    );
    let parent = genesis_header(&g, d(4), d(5));
    let keys: Vec<ValidatorKey> = g
        .members()
        .unwrap()
        .iter()
        .map(|m| ValidatorKey::from_bytes(&m.public_key).unwrap())
        .collect();
    for view in 1..=keys.len() as u64 {
        let block = child(&g, &parent, view);
        let led = keys.iter().position(|k| *k == leader(&g, view)).unwrap();
        assert_eq!(check(&chain, &block, &parent).unwrap(), g.payouts[led]);
    }
    let mut short = g.clone();
    short.payouts.pop();
    assert!(matches!(
        Chain::of(&short.encode()),
        Err(genesis::GenesisError::Body(_))
    ));
}
