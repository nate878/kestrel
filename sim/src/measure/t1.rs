//! Storage spec, Measurements S4 reports (M-2): wallet-trust T1's bytes from signed fixtures,
//! itemised as in wallet-trust's Sizes table: a checkpoint, its header and committee, 7 catch-up
//! bundles (terminal header, finalization, next committee), then the proof reply carrying the
//! latest header and finalization. The latest header is the first of the seventh epoch after
//! the checkpoint's, about 7 days later: the fixture includes seven catch-up bundles, one more
//! than the live T1 scenario. The wallet verifies each reply's proof against the state root of
//! the header it carries. Live T1, with epoch changes and handoff verification, is M3's (owner,
//! 2026-12-12; decision 0030).

use commonware_codec::Encode as _;
use commonware_consensus::simplex::types::{Finalization, Proposal, Subject};
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::certificate::{Signers, Verifier as _};
use commonware_cryptography::sha256::Digest;
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Sequential;
use commonware_runtime::Runner as _;
use commonware_utils::Participant;
use kestrel_consensus::certificate::Certificate;
use kestrel_consensus::committee::{Committee, Member};
use kestrel_consensus::key::{ValidatorKey, VoteSignature};
use kestrel_consensus::scheme::{CommitteeVerifier, Scheme};
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey, PRIVATE_KEY_LEN};
use kestrel_crypto::context::{CompositeContext, CompositeRole, SlhContext, SlhRole};
use kestrel_crypto::slh::{SlhPurpose, SlhSigningKey};
use kestrel_execution::state::Key;
use kestrel_protocol::header::{Header, block_digest};
use kestrel_protocol::state::scheme1;
use kestrel_wallet::frame::{Bundle, Kind, Reply, Status};
use kestrel_wallet::proof::StateProof;
use rand::{SeedableRng as _, rngs::StdRng};

use super::state::{proof, sample};
use super::{Fields, Shape, TempDir, absent, account, build, header};
use crate::coded::block::Commit;
use crate::committee::CHAIN;
use kestrel_consensus::genesis::GENESIS_CODING;

/// Catch-up bundles, as wallet-trust's Sizes row counts them.
const CATCH_UP: u64 = 7;

/// Heights per epoch: about one day at 250 ms.
const EPOCH: u64 = 345_600;

/// The checkpoint's epoch: 7 epochs before the latest header's.
const CHECKPOINT_EPOCH: u64 = 10;

/// The state the proof is of, and the accounts and absent keys whose largest proof is counted.
const ACCOUNTS: u64 = 1_000_000;
const PROOFS: u64 = 100;

/// Under 1 MB at 20 members (wallet-trust T1).
const PASS_BAR: usize = 1_000_000;

/// `n` equally weighted members, in committee order, with their vote keys.
struct Signed {
    keys: Vec<CompositeSigningKey>,
    verifier: CommitteeVerifier,
    record: Vec<u8>,
    quorum: usize,
}

fn committee(n: usize, epoch: u64) -> Signed {
    let mut pairs: Vec<(CompositeSigningKey, ValidatorKey)> = (0..n)
        .map(|i| {
            let mut seed = [0x71; PRIVATE_KEY_LEN];
            seed[..8].copy_from_slice(&(i as u64 + 1).to_be_bytes());
            let key = CompositeSigningKey::from_bytes(&seed, CompositePurpose::ValidatorConsensus)
                .expect("a vote key");
            let public = key.public_key().into();
            (key, public)
        })
        .collect();
    pairs.sort_by(|a, b| a.1.cmp(&b.1));
    let members: Vec<Member> = pairs
        .iter()
        .map(|(_, key)| Member {
            key: key.clone(),
            weight: 1,
        })
        .collect();
    // Wallet-trust, Committee record.
    let mut record = vec![0x01];
    record.extend_from_slice(&epoch.to_be_bytes());
    record.extend_from_slice(&(epoch * EPOCH).to_be_bytes());
    record.extend_from_slice(&(n as u16).to_be_bytes());
    for member in &members {
        record.extend_from_slice(&0x0001u16.to_be_bytes());
        record.extend_from_slice(member.key.composite().as_bytes());
        record.extend_from_slice(&member.weight.to_be_bytes());
    }
    assert_eq!(record.len(), 19 + 1_354 * n);
    let committee = Committee::new(members).expect("a committee record E3 accepts");
    // Q = ⌊2W/3⌋ + 1 with unit weights is the number of signers.
    let quorum = usize::try_from(committee.quorum()).expect("a small quorum");
    Signed {
        keys: pairs.into_iter().map(|(key, _)| key).collect(),
        verifier: CommitteeVerifier::new(&CHAIN, &committee),
        record,
        quorum,
    }
}

/// C4's M for a finalize vote, framed as CW's `union_unique` (consensus spec V2; the reference
/// copy in `kestrel-consensus`'s tests). The verifier below proves the framing.
fn finalize_message(proposal: &Proposal<Commit>) -> Vec<u8> {
    let namespace = b"KESTREL_SIMPLEX_FINALIZE";
    let mut message = vec![namespace.len() as u8];
    message.extend_from_slice(namespace);
    message.extend_from_slice(&proposal.encode());
    message
}

/// The finalization of `header` by a quorum of `signed`, in CW's encoding, after the wallet's
/// weighted verifier accepted it.
fn finalization(signed: &Signed, epoch: u64, header: &[u8]) -> Vec<u8> {
    let height = Header::decode(header).expect("a HeaderV1").height;
    let digest = block_digest(header);
    let coding_root = Sha256::hash(&[b"coding".as_slice(), header]);
    let context = Sha256::hash(&[b"context".as_slice(), header]);
    let payload = Commit::from((digest, coding_root, context, GENESIS_CODING));
    // About one view per block.
    let proposal = Proposal::new(
        Round::new(Epoch::new(epoch), View::new(height)),
        View::new(height - 1),
        payload,
    );
    let ctx = CompositeContext::new(CompositeRole::Vote, &CHAIN);
    let message = finalize_message(&proposal);
    let signatures = signed.keys[..signed.quorum]
        .iter()
        .map(|key| VoteSignature(key.sign(&ctx, &message).expect("sign")))
        .collect();
    let signers = Signers::new(
        signed.keys.len() as u32,
        (0..signed.quorum as u32).map(Participant::new),
    )
    .expect("signers");
    let certificate = Certificate {
        signers,
        signatures,
    };
    let subject = Subject::Finalize {
        proposal: &proposal,
    };
    let mut rng = StdRng::seed_from_u64(0);
    assert!(
        signed
            .verifier
            .verify_certificate(&mut rng, subject, &certificate, &Sequential),
        "the fixture finalization verifies"
    );
    Finalization::<Scheme, Commit> {
        proposal,
        certificate,
    }
    .encode()
    .to_vec()
}

/// The terminal header of `epoch`, committing to `next`'s record.
fn terminal(epoch: u64, next: &[u8]) -> Vec<u8> {
    header(&Fields {
        height: (epoch + 1) * EPOCH - 1,
        epoch,
        next_committee: Sha256::hash(&[b"KESTREL-COMMITTEE".as_slice(), next]).0,
        ..Fields::default()
    })
}

/// A checkpoint of `terminal` (wallet-trust, Checkpoint), signed by C and verified.
fn checkpoint(epoch: u64, terminal: &[u8]) -> Vec<u8> {
    let height = Header::decode(terminal).expect("a HeaderV1").height;
    let mut body = vec![0x01];
    body.extend_from_slice(&epoch.to_be_bytes());
    body.extend_from_slice(&height.to_be_bytes());
    body.extend_from_slice(&block_digest(terminal).0);
    body.extend_from_slice(&(1_800_000_000_000 + height * 250).to_be_bytes());
    let key = SlhSigningKey::from_seed(&[0x43; 48], SlhPurpose::Checkpoint);
    let ctx = SlhContext::new(SlhRole::Checkpoint, &CHAIN);
    let signature = key.sign(&ctx, &body).expect("sign the checkpoint");
    key.public_key()
        .verify(&ctx, &body, &signature)
        .expect("the checkpoint verifies");
    body.extend_from_slice(&signature);
    body
}

/// One committee size's bytes: the checkpoint with its header and committee, one catch-up
/// bundle, and the final reply for each proof.
fn bytes(
    n: usize,
    proofs: &[(Key, Vec<u8>); 2],
    state_root: &Digest,
) -> (usize, usize, [usize; 2]) {
    let first = committee(n, CHECKPOINT_EPOCH + 1);
    let start = terminal(CHECKPOINT_EPOCH, &first.record);
    let start = checkpoint(CHECKPOINT_EPOCH, &start).len() + start.len() + first.record.len();
    let mut bundles = 0;
    for epoch in CHECKPOINT_EPOCH + 1..=CHECKPOINT_EPOCH + CATCH_UP {
        let signed = committee(n, epoch);
        let next = committee(n, epoch + 1);
        let header = terminal(epoch, &next.record);
        bundles += header.len() + finalization(&signed, epoch, &header).len() + next.record.len();
    }
    let latest_epoch = CHECKPOINT_EPOCH + CATCH_UP + 1;
    let latest = header(&Fields {
        height: latest_epoch * EPOCH,
        epoch: latest_epoch,
        state_root: Some(state_root.0),
        ..Fields::default()
    });
    let fin = finalization(&committee(n, latest_epoch), latest_epoch, &latest);
    let replies = proofs.clone().map(|(key, proof)| {
        let frame = Reply {
            id: 1,
            status: Status::Proof {
                proof,
                bundle: Some(Bundle {
                    header: latest.clone(),
                    committee: None,
                    finalization: fin.clone(),
                }),
            },
        }
        .encode(Kind::State)
        .expect("a reply frame");
        verify(&frame, &key);
        frame.len()
    });
    (start, bundles, replies)
}

/// The wallet's check of a state reply: the proof verifies against the state root of the header
/// the reply carries, for the account asked about.
fn verify(frame: &[u8], key: &Key) {
    let Reply {
        status: Status::Proof { proof, bundle },
        ..
    } = Reply::decode(frame, Kind::State).expect("a reply frame")
    else {
        unreachable!("a proof reply");
    };
    let header = Header::decode(&bundle.expect("a bundle").header).expect("a HeaderV1");
    StateProof::decode(&proof)
        .expect("a state proof")
        .verify(&header.state_root, key)
        .expect("the wallet verifies the reply");
}

/// M-2 at 7, 19 and 20 members: under 1 MB at 20, for a balance and for an absence.
#[test]
#[ignore = "S4 measurement; run by hand (storage spec, Measurements S4 reports)"]
fn measure_t1_fixture_bytes() {
    let dir = TempDir::new("t1");
    let (proofs, state_root) = dir.runner().start(|ctx| async move {
        let state = build(&ctx, "t1", Shape::Apart, ACCOUNTS).await;
        let mut largest = [(account(0), Vec::new()), (absent(0), Vec::new())];
        for s in 0..PROOFS {
            let keys = [account(sample(ACCOUNTS, s)), absent(s)];
            for ((slot, key), present) in largest.iter_mut().zip(keys).zip([true, false]) {
                let p = proof(&state, &key, present).await;
                if p.len() > slot.1.len() {
                    *slot = (key, p);
                }
            }
        }
        (largest, scheme1(&state.root()))
    });
    println!(
        "Largest of {PROOFS} proofs at {ACCOUNTS} accounts: balance {} bytes, absence {} bytes",
        proofs[0].1.len(),
        proofs[1].1.len()
    );
    println!(
        "| Members | Checkpoint, header, committee | {CATCH_UP} bundles | Reply (balance) | Total \
         (balance) | Total (absence) |"
    );
    println!("| --- | --- | --- | --- | --- | --- |");
    for n in [7, 19, 20] {
        let (start, bundles, [balance, absence]) = bytes(n, &proofs, &state_root);
        let totals = [start + bundles + balance, start + bundles + absence];
        println!(
            "| {n} | {start} | {bundles} | {balance} | {} | {} |",
            totals[0], totals[1]
        );
        if n == 20 {
            assert!(totals.iter().all(|&t| t < PASS_BAR), "{totals:?}");
        }
    }
}
