use super::*;
use commonware_codec::Encode as _;
use commonware_consensus::marshal::coding::types::coding_config_for_participants;
use commonware_consensus::simplex::types::{Finalization, Notarization, Notarize, Proposal};
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::certificate::{Attestation, Signers};
use commonware_cryptography::sha256::Digest;
use commonware_runtime::{IoBuf, Runner as _};
use commonware_utils::Participant;
use commonware_utils::channel::mpsc;
use kestrel_consensus::certificate::Certificate as Signed;
use kestrel_consensus::key::VoteSignature;
use kestrel_crypto::composite::SIGNATURE_LEN;
use kestrel_execution::store::testing_chain::genesis;
use std::collections::BTreeSet;

fn first_member() -> ValidatorKey {
    let admitted = kestrel_execution::genesis::admit(&genesis(4, 1)).unwrap();
    admitted.committee().members()[0].key.clone()
}

/// The widest proposal: every varint at its widest.
fn widest_proposal() -> Proposal<Commit> {
    let digest = Digest::from([0x11; 32]);
    let payload = Commit::from((digest, digest, digest, coding_config_for_participants(127)));
    Proposal::new(
        Round::new(Epoch::new(u64::MAX), View::new(u64::MAX)),
        View::new(u64::MAX - 1),
        payload,
    )
}

/// A certificate every admitted member signed; the codec reads signatures as bytes.
fn all_signed() -> Signed {
    let n = MAX_ADMITTED as u32;
    Signed {
        signers: Signers::new(n, (0..n).map(Participant::new)).unwrap(),
        signatures: vec![VoteSignature([0; SIGNATURE_LEN]); MAX_ADMITTED],
    }
}

/// C1: eight distinct channels, each with a frame limit and a per-peer rate at burst 1 (votes 3); the
/// engine takes the five consensus ones (PS1); a frame over its channel's limit is dropped
/// before decoding, and one at the limit passes.
#[test]
fn channels_distinct_and_bounded() {
    let ids: BTreeSet<_> = ALL.iter().collect();
    assert_eq!(ids.len(), 8);
    // PS1: the two networks split the channels, and clients reach only the ingress network's.
    let networks: BTreeSet<_> = CONSENSUS_NETWORK.iter().chain(&INGRESS).collect();
    assert_eq!(networks, ids);
    assert_eq!(CONSENSUS_NETWORK.len() + INGRESS.len(), ALL.len());
    assert!(CONSENSUS.iter().all(|c| CONSENSUS_NETWORK.contains(c)));
    assert_eq!(INGRESS, [TRANSACTIONS, PROOFS]);

    let rates = [
        (VOTES, 256),
        (CERTIFICATES, 64),
        (RESOLVER, 64),
        (SHARDS, 64),
        (BACKFILL, 16),
        (SYNC, 16),
        (PROOFS, 16),
        (TRANSACTIONS, 512),
    ];
    for (channel, per_second) in rates {
        let q = quota(channel);
        let expected = if channel == VOTES { 3 } else { 1 };
        assert_eq!(q.burst_size().get(), expected, "channel {channel}");
        assert_eq!(
            q.replenish_interval(),
            core::time::Duration::from_secs(1) / per_second,
            "channel {channel}"
        );
    }

    let limits = Limits::compute(&first_member());
    for channel in ALL {
        let limit = limits.of(channel).unwrap();
        assert!(
            limit > 0 && limit <= limits.max_message(),
            "channel {channel}"
        );
    }
    assert_eq!(limits.of(8), None);

    commonware_runtime::deterministic::Runner::default().start(|_| async move {
        let (tx, rx) = mpsc::channel(4);
        let mut framed = Framed::new(Fake(rx), 3);
        for len in [4, 3, 9, 0] {
            tx.send((first_member(), IoBuf::from(vec![7; len])))
                .await
                .unwrap();
        }
        drop(tx);
        assert_eq!(framed.recv().await.unwrap().1.len(), 3);
        assert_eq!(framed.recv().await.unwrap().1.len(), 0);
        assert!(framed.recv().await.is_err());
    });
}

/// C2: each limit is at least its type's largest encoding (certificates at n = 127, marshal's and
/// the resolver's framing included), and queued input at each channel's burst stays within 320 MiB:
/// 19 peers on the consensus network, 4 clients on the ingress network. The values are pinned so a
/// CW or Kestrel change that moves them is seen.
#[test]
fn message_limits_cover_every_kind() {
    let limits = Limits::compute(&first_member());
    let proposal = widest_proposal();

    // The largest vote: the widest proposal, the widest signer, a full signature.
    let vote = Vote::<Scheme, Commit>::Notarize(Notarize {
        proposal: proposal.clone(),
        attestation: Attestation {
            signer: Participant::new(u32::MAX),
            signature: VoteSignature([0; SIGNATURE_LEN]).into(),
        },
    });
    assert_eq!(vote.encode().len(), limits.votes);

    // The largest certificates: every admitted member signed.
    let notarization = Notarization::<Scheme, Commit> {
        proposal: proposal.clone(),
        certificate: all_signed(),
    };
    let finalization = Finalization::<Scheme, Commit> {
        proposal,
        certificate: all_signed(),
    };
    for certificate in [
        Certificate::Notarization(notarization.clone()),
        Certificate::Finalization(finalization.clone()),
    ] {
        assert!(certificate.encode().len() <= limits.certificates);
    }
    // The resolver's response frames a certificate.
    assert!(limits.resolver > limits.certificates && limits.resolver > limits.votes);

    // Backfill: a notarization with the largest coded block, or a finalization with the largest
    // block, inside the resolver's framing; it also covers the widest shard.
    let block = Block::max_encode_size(&first_member());
    let coded = Variant::max_backfill_block_size(block);
    assert!(notarization.encode().len() + coded < limits.backfill);
    assert!(finalization.encode().len() + block < limits.backfill);
    assert!(limits.shards < limits.backfill);

    // The client and sync channels' own bounds.
    assert_eq!(limits.transactions, TX_MAX);
    assert_eq!(limits.proofs, REPLY_MAX);
    assert_eq!(limits.sync, SYNC_REPLY_MAX);

    // C2.
    assert_eq!(limits.max_message(), limits.backfill);
    assert_eq!(limits.max_message_of(&CONSENSUS_NETWORK), limits.backfill);
    assert_eq!(limits.max_message_of(&INGRESS), REPLY_MAX);
    // (3 + 5 × 1) × 19 × 1,364,224 + 2 × 5 × 524,288 = 207,362,048 + 5,242,880 = 212,604,928
    // bytes, against 335,544,320 (the ingress network counts its node itself, as CW does).
    assert_eq!(limits.queued(), 212_604_928);
    assert!(limits.queued() <= QUEUED_MAX);

    assert_eq!(
        limits,
        Limits {
            votes: 2_620,
            certificates: 315_628,
            resolver: 315_642,
            backfill: 1_364_224,
            shards: 524_508,
            sync: 1_048_576,
            proofs: 524_288,
            transactions: 8_192,
        }
    );
}

/// A receiver over a test channel.
#[derive(Debug)]
struct Fake(mpsc::Receiver<(ValidatorKey, IoBuf)>);

#[derive(Debug)]
struct Closed;

impl core::fmt::Display for Closed {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        write!(f, "closed")
    }
}

impl std::error::Error for Closed {}

impl Receiver for Fake {
    type Error = Closed;
    type PublicKey = ValidatorKey;

    async fn recv(&mut self) -> Result<Message<Self::PublicKey>, Self::Error> {
        self.0.recv().await.ok_or(Closed)
    }

    fn capacity(&self) -> NonZeroUsize {
        NonZeroUsize::MIN
    }
}
