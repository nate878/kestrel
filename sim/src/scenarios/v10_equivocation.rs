//! V10 through Commonware's batcher and reporter: equivocation is judged by message. A member
//! that sends its notarize for one subject, then the same subject with changed signature bytes,
//! gives no equivocation evidence. The changed bytes are the encoding malleations a lax decoder
//! would accept (Ed25519 S + L, a non-zero ML-DSA hint padding byte), a flipped bit, and a
//! second valid signature (hedged ML-DSA, from `kestrel-consensus`'s test-only fixture).
//!
//! A member whose batcher still holds the first vote blocks the sender, as shipped (CW
//! `batcher/round.rs:262-270`); one that has already compacted the view's votes (the view is
//! certified) drops the second silently (`batcher/votes.rs`). Either way there is no evidence.
//! Here both votes are sent 1 ms apart, before any member certifies the view, so every member
//! must block, and CW's log of each block must name that comparison.

use std::time::Duration;

use commonware_codec::Encode as _;
use commonware_consensus::simplex::types::{Notarize, Subject, Vote};
use commonware_consensus::types::View;
use commonware_p2p::{Recipients, Sender as _};
use commonware_parallel::Sequential;
use commonware_runtime::{Clock as _, Runner as _};
use kestrel_consensus::scheme::Scheme;

use rand::{SeedableRng as _, rngs::StdRng};

use crate::capture::Blocks;
use crate::committee::Validators;
use crate::forge;
use crate::harness::{EPOCH, Sim, runner};
use crate::ledger::D;
use crate::network::{self, Home};

/// The member that sends the changed bytes; it runs no engine.
const M: usize = 6;

/// The Ed25519 group order L, little-endian.
const L: [u8; 32] = [
    0xed, 0xd3, 0xf5, 0x5c, 0x1a, 0x63, 0x12, 0x58, 0xd6, 0x9c, 0xf7, 0xa2, 0xde, 0xf9, 0xde, 0x14,
    0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0x10,
];
/// ML-DSA-44: the signature is 2,420 bytes; its hint is the last ω + k = 84 bytes.
const MLDSA_SIG: usize = 2420;
const OMEGA: usize = 80;

/// Every case, by name. The first three are encodings a lax decoder would accept as the
/// same signature; the last is a second valid signature, from hedged ML-DSA.
const CASES: [&str; 4] = [
    "Ed25519 S + L",
    "ML-DSA hint padding",
    "flipped bit",
    "hedged ML-DSA (valid)",
];

/// `genuine` with the signature the case `name` gives, made from `genuine` itself.
fn other(
    name: &str,
    validators: &Validators,
    genuine: &Notarize<Scheme, D>,
) -> Notarize<Scheme, D> {
    let sig = genuine
        .attestation
        .signature
        .get()
        .expect("signature")
        .clone();
    let mut changed = genuine.clone();
    let mut bytes = sig.clone();
    match name {
        "Ed25519 S + L" => {
            let mut carry = 0u16;
            for (b, l) in bytes.0[MLDSA_SIG + 32..].iter_mut().zip(L) {
                let v = u16::from(*b) + u16::from(l) + carry;
                *b = v as u8;
                carry = v >> 8;
            }
        }
        "ML-DSA hint padding" => {
            let used = usize::from(sig.0[MLDSA_SIG - 1]);
            assert!(used < OMEGA, "the genuine signature leaves no hint padding");
            bytes.0[MLDSA_SIG - (OMEGA + 4) + used] = 1;
        }
        "flipped bit" => bytes.0[7] ^= 1,
        "hedged ML-DSA (valid)" => {
            let subject = Subject::Notarize {
                proposal: &genuine.proposal,
            };
            let mut rng = StdRng::seed_from_u64(0x0a10);
            changed.attestation = validators
                .scheme(M)
                .sign_hedged_for_test(subject, &mut rng)
                .expect("member signs");
            return changed;
        }
        _ => unreachable!("unknown case {name}"),
    }
    changed.attestation.signature = bytes.into();
    changed
}

/// The vendored batcher's same-subject comparison for notarizes (`batcher/round.rs`): same
/// proposal, other bytes, block as "invalid signature". The batch verifier logs the same text
/// from another site (`batcher/actor.rs`), so V10 checks the file and line, read here from the
/// vendored source (which vendor-check pins to the published crate plus the patches).
fn comparison_site() -> (&'static str, u32) {
    const FILE: &str = "commonware-consensus/src/simplex/actors/batcher/round.rs";
    let source =
        include_str!("../../../vendor/commonware-consensus/src/simplex/actors/batcher/round.rs");
    let lines: Vec<&str> = source.lines().collect();
    let branch = lines
        .iter()
        .position(|l| l.trim() == "} else if previous != &notarize {")
        .expect("the notarize comparison branch");
    assert!(
        lines[branch + 1].contains(r#"block!(self.blocker, sender, "invalid signature")"#),
        "the comparison branch blocks as \"invalid signature\""
    );
    (FILE, u32::try_from(branch + 2).expect("line"))
}

#[test]
fn v10_same_subject_other_bytes_is_not_evidence() {
    for (case, name) in CASES.into_iter().enumerate() {
        let blocks = Blocks::default();
        let logged = blocks.0.clone();
        tracing::subscriber::with_default(blocks, || {
            runner(100 + case as u64, Duration::from_secs(300)).start(|context| async move {
                let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(100)).await;
                let honest: Vec<usize> = (0..7).filter(|&i| i != M).collect();
                let mut channels = network::register(&sim.oracle, &sim.validators.keys[M]).await;
                for &i in &honest {
                    sim.start(i).await;
                }
                sim.finalized(&honest, View::new(5)).await;

                // A view no member has certified yet but every member admits: with rotating
                // terms a vote is admitted up to the current view + 1 (CW `simplex/mod.rs:753`).
                let view = honest
                    .iter()
                    .map(|&i| sim.last_finalized(i).get())
                    .min()
                    .expect("members")
                    + 2;
                let proposal = forge::proposal(EPOCH, view, view - 1, b"M's subject");
                let genuine = forge::notarize(&sim.validators, M, &proposal);
                let changed = other(name, &sim.validators, &genuine);
                assert_ne!(changed, genuine, "{name}: the bytes differ");
                let valid = changed.verify(
                    &mut StdRng::seed_from_u64(1),
                    &sim.validators.scheme(0),
                    &Sequential,
                );
                assert_eq!(valid, name == "hedged ML-DSA (valid)", "{name}: validity");
                for vote in [genuine, changed] {
                    let bytes = Vote::<Scheme, D>::Notarize(vote).encode().to_vec();
                    let sent = channels.vote.0.send(Recipients::All, bytes, true);
                    assert_eq!(
                        sent.len(),
                        6,
                        "{name}: the vote reaches every honest member"
                    );
                    sim.context.sleep(Duration::from_millis(1)).await;
                }
                sim.finalized(&honest, View::new(view + 10)).await;

                // No evidence: none reported, valid or not (the mock reporter keeps only valid
                // evidence in `faults`, so count the raw reports), and none kept.
                assert_eq!(
                    sim.ledger.raw_evidence(),
                    vec![],
                    "{name}: evidence was reported"
                );
                for &i in &honest {
                    assert!(
                        sim.reporter(i).faults.lock().is_empty(),
                        "{name}: member {i} kept equivocation evidence"
                    );
                }
                // Both votes reach every member before the view is certified, so each compares
                // them (CW `batcher/round.rs:262-270`): same proposal, other bytes, which blocks
                // the sender as "invalid signature" and reports nothing. Every honest member
                // must have taken that branch, and only that one.
                let m_key = format!("{:?}", sim.validators.keys[M]);
                let sites: Vec<(String, String, u32)> = logged
                    .lock()
                    .iter()
                    .filter(|b| b.peer == m_key)
                    .map(|b| (b.reason.clone(), b.file.clone(), b.line))
                    .collect();
                let (file, line) = comparison_site();
                assert_eq!(
                    sites.len(),
                    6,
                    "{name}: one block of M per member: {sites:?}"
                );
                for (reason, logged_file, logged_line) in &sites {
                    assert!(
                        reason == "invalid signature"
                            && logged_file.ends_with(file)
                            && *logged_line == line,
                        "{name}: a block of M came from another check: {sites:?}"
                    );
                }
                let blocked = sim.oracle.blocked().await.expect("blocked");
                for &i in &honest {
                    assert!(
                        blocked.contains(&(
                            sim.validators.keys[i].clone(),
                            sim.validators.keys[M].clone()
                        )),
                        "{name}: member {i} did not block M"
                    );
                }
                sim.check(&[M]);
            });
        });
    }
}
