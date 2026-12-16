//! Wallet-trust E1, E2 and E4 under the genesis committee, with real composite finalizations.

use commonware_codec::{Copying, DecodeExt as _, Encode as _};
use commonware_consensus::simplex::types::{Finalization, Finalize, Proposal};
use commonware_consensus::types::{Epoch, Round, View};
use commonware_parallel::Sequential;
use commonware_utils::iter::NonEmpty;
use kestrel_consensus::committee::AdmittedCommittee;
use kestrel_consensus::finalization::CodedCommitment;
use kestrel_consensus::key::ValidatorKey;
use kestrel_consensus::scheme::Scheme;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};
use kestrel_protocol::genesis::Genesis;

use super::*;

pub(crate) struct Chain {
    pub body: Vec<u8>,
    pub pins: Pins,
    schemes: Vec<Scheme>,
}

/// Four members with weight 1, sorted as the record requires; member `i` signs as `schemes[i]`.
pub(crate) fn chain(seed: u8) -> Chain {
    let mut keys: Vec<CompositeSigningKey> = (0..4u8)
        .map(|i| {
            CompositeSigningKey::from_bytes(
                &[seed ^ (i + 1); 64],
                CompositePurpose::ValidatorConsensus,
            )
            .unwrap()
        })
        .collect();
    keys.sort_by_key(|k| ValidatorKey::from(k.public_key()));
    let mut record = vec![1];
    record.extend_from_slice(&0u64.to_be_bytes());
    record.extend_from_slice(&1u64.to_be_bytes());
    record.extend_from_slice(&4u16.to_be_bytes());
    for k in &keys {
        record.extend_from_slice(&1u16.to_be_bytes());
        record.extend_from_slice(ValidatorKey::from(k.public_key()).as_ref());
        record.extend_from_slice(&1u64.to_be_bytes());
    }
    let genesis = Genesis {
        time_ms: 1_000,
        epoch_length: EPOCH_LENGTH_M1,
        fee_per_byte: 1_000,
        sig_fee: 100_000,
        creation_fee: 30_000_000,
        committee_record: record,
        payouts: (0..4u8)
            .map(|i| kestrel_crypto::address::Address::from_hash([i; 32]))
            .collect(),
        accounts: Vec::new(),
    };
    let body = genesis.encode();
    let id = chain_id(&body);
    let admitted = kestrel_execution::genesis::admit(&genesis).unwrap();
    let header = genesis_header(&genesis, &id);
    let pins = Pins::new(&body, &header.encode()).unwrap();
    let schemes = keys
        .into_iter()
        .map(|k| Scheme::new(&id, &admitted, k).unwrap())
        .collect();
    let _: &AdmittedCommittee = &admitted;
    Chain {
        body,
        pins,
        schemes,
    }
}

/// The genesis header with a stand-in state root, the one root `Pins` cannot check without
/// the genesis state; the history root is the empty MMR's.
pub(crate) fn genesis_header(genesis: &Genesis, id: &ChainId) -> HeaderM1 {
    let mut h = kestrel_execution::genesis::header(
        genesis,
        Digest::from([7; 32]),
        crate::anchor::empty_history_root().unwrap(),
    );
    h.chain_id = *id;
    h
}

impl Chain {
    /// A well-formed header at `height` and `time` on this chain.
    pub fn header(&self, height: u64, time: u64, salt: u8) -> HeaderM1 {
        let mut h = self.pins.genesis;
        h.height = height;
        h.timestamp_ms = time;
        h.parent = Digest::from([salt; 32]);
        h.next_committee = Digest::from([0; 32]);
        h
    }

    /// A finalization of `block` in `epoch`, signed by members `signers`.
    pub fn finalization(&self, block: &Digest, epoch: u64, signers: &[usize]) -> Vec<u8> {
        let mut payload = [0u8; 100];
        payload[..32].copy_from_slice(&block.0);
        payload[96..].copy_from_slice(&[0, 1, 0, 1]);
        let commitment = CodedCommitment::decode(Copying(&payload[..])).unwrap();
        let proposal = Proposal::new(
            Round::new(Epoch::new(epoch), View::new(5)),
            View::new(4),
            commitment,
        );
        let votes: Vec<_> = signers
            .iter()
            .map(|&i| Finalize::sign(&self.schemes[i], proposal.clone()).unwrap())
            .collect();
        Finalization::from_finalizes(
            &self.schemes[0],
            NonEmpty::try_new(votes.iter()).unwrap(),
            &Sequential,
        )
        .unwrap()
        .encode()
        .to_vec()
    }

    pub fn evidence(&self, h: &HeaderM1) -> (Vec<u8>, Vec<u8>) {
        (
            h.encode().to_vec(),
            self.finalization(&h.digest(), 0, &[0, 1, 2]),
        )
    }
}

fn advance(c: &Chain, a: &Anchor, h: &HeaderM1) -> Anchor {
    let (header, f) = c.evidence(h);
    a.accept(&c.pins, &header, &f).unwrap().unwrap()
}

#[test]
fn accept_advances_on_quorum() {
    let c = chain(0);
    let g = Anchor::genesis(&c.pins);
    let next = advance(&c, &g, &c.header(5, 2_000, 1));
    assert_eq!(next.header.height, 5);
    assert_eq!(next.digest, c.header(5, 2_000, 1).digest());
}

#[test]
fn accept_rejects_lower_height() {
    let c = chain(0);
    let a = advance(&c, &Anchor::genesis(&c.pins), &c.header(10, 3_000, 1));
    let (h, f) = c.evidence(&c.header(9, 4_000, 2));
    assert_eq!(a.accept(&c.pins, &h, &f), Err(Reject::Lower));
    // Higher, but not later.
    let (h, f) = c.evidence(&c.header(11, 3_000, 2));
    assert_eq!(a.accept(&c.pins, &h, &f), Err(Reject::Lower));
}

/// E4 step 2 and C5; also X1c's `devnet_same_height_conflict_alarms`: a devnet wallet keeps the
/// alarm.
#[test]
fn accept_same_height_other_digest_alarms() {
    let c = chain(0);
    let first = c.header(10, 3_000, 1);
    let a = advance(&c, &Anchor::genesis(&c.pins), &first);
    let (h, f) = c.evidence(&first);
    assert_eq!(a.accept(&c.pins, &h, &f), Ok(None));
    let (h, f) = c.evidence(&c.header(10, 3_000, 2));
    assert_eq!(a.accept(&c.pins, &h, &f), Err(Reject::Alarm));
    // Without a quorum's valid signatures (one signature byte flipped), no alarm.
    let other = c.header(10, 3_000, 3);
    let mut weak = c.finalization(&other.digest(), 0, &[0, 1, 2]);
    *weak.last_mut().unwrap() ^= 1;
    assert_eq!(
        a.accept(&c.pins, &other.encode(), &weak),
        Err(Reject::Evidence)
    );
}

#[test]
fn devnet_same_height_conflict_alarms() {
    accept_same_height_other_digest_alarms();
}

#[test]
fn accept_requires_epoch_of_committee() {
    let c = chain(0);
    let g = Anchor::genesis(&c.pins);
    let h = c.header(5, 2_000, 1);
    let f = c.finalization(&h.digest(), 1, &[0, 1, 2]);
    assert_eq!(g.accept(&c.pins, &h.encode(), &f), Err(Reject::Evidence));
    let mut wrong = h;
    wrong.epoch = 1;
    let f = c.finalization(&wrong.digest(), 1, &[0, 1, 2]);
    assert_eq!(
        g.accept(&c.pins, &wrong.encode(), &f),
        Err(Reject::Shape("epoch"))
    );
    // A well-formed epoch-1 header (height 2⁶³) with epoch-0 evidence: not the committee's epoch.
    let mut later = c.header(EPOCH_LENGTH_M1, 2_000, 1);
    later.epoch = 1;
    let f = c.finalization(&later.digest(), 0, &[0, 1, 2]);
    assert_eq!(
        g.accept(&c.pins, &later.encode(), &f),
        Err(Reject::Evidence)
    );
}

#[test]
fn accept_rejects_bad_evidence_and_shape() {
    let c = chain(0);
    let g = Anchor::genesis(&c.pins);
    let h = c.header(5, 2_000, 1);
    // Another block's finalization.
    let f = c.finalization(&c.header(5, 2_000, 9).digest(), 0, &[0, 1, 2]);
    assert_eq!(g.accept(&c.pins, &h.encode(), &f), Err(Reject::Evidence));
    // Another committee's quorum.
    let other = chain(0x55);
    let f = other.finalization(&h.digest(), 0, &[0, 1, 2]);
    assert_eq!(g.accept(&c.pins, &h.encode(), &f), Err(Reject::Evidence));
    // A committee hash off the boundary.
    let mut odd = h;
    odd.next_committee = Digest::from([1; 32]);
    let (b, f) = c.evidence(&odd);
    assert_eq!(
        g.accept(&c.pins, &b, &f),
        Err(Reject::Shape("next_committee"))
    );
    // Truncated bytes.
    assert!(matches!(
        g.accept(&c.pins, &b[..100], &f),
        Err(Reject::Header(_))
    ));
}

/// X1: another chain's header is refused before its evidence is read.
#[test]
fn other_chain_refused() {
    let (c, other) = (chain(0), chain(0x55));
    let h = other.header(5, 2_000, 1);
    let f = other.finalization(&h.digest(), 0, &[0, 1, 2]);
    assert_eq!(
        Anchor::genesis(&c.pins).accept(&c.pins, &h.encode(), &f),
        Err(Reject::OtherChain)
    );
}

#[test]
fn pins_check_the_genesis_header() {
    let c = chain(0);
    let genesis = Genesis::decode(&c.body).unwrap();
    let id = chain_id(&c.body);
    let mut h = genesis_header(&genesis, &id);
    h.timestamp_ms += 1;
    assert_eq!(
        Pins::new(&c.body, &h.encode()).unwrap_err(),
        PinError::NotGenesis("timestamp_ms")
    );
    let mut h = genesis_header(&genesis, &id);
    h.next_committee = Digest::from([0; 32]);
    assert_eq!(
        Pins::new(&c.body, &h.encode()).unwrap_err(),
        PinError::NotGenesis("next_committee")
    ); // The genesis carries the root of no leaves (storage M1), which needs no genesis state.
    let mut h = genesis_header(&genesis, &id);
    h.history_root = Digest::from([8; 32]);
    assert_eq!(
        Pins::new(&c.body, &h.encode()).unwrap_err(),
        PinError::NotGenesis("history_root")
    );
}

/// The empty history root `Pins` checks is the one a fresh execution history MMR gives, which a
/// store's genesis header carries (protocol P5).
#[test]
fn empty_history_root_matches_execution() {
    let root = crate::proof::fixtures::run(|ctx| async move {
        kestrel_execution::history::History::init(ctx, "empty", Sequential)
            .await
            .unwrap()
            .root()
            .unwrap()
    });
    assert_eq!(Some(root), crate::anchor::empty_history_root());
}
