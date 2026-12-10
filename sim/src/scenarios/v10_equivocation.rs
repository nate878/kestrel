//! V10 through Commonware's batcher and reporter: equivocation is judged by message. A member
//! that sends its notarize for one subject, then the same subject with changed signature bytes,
//! gives no equivocation evidence. The changed bytes are the encoding malleations a lax decoder
//! would accept (Ed25519 S + L, a non-zero ML-DSA hint padding byte) and a flipped bit.
//!
//! A member whose batcher still holds the first vote blocks the sender, as shipped (CW
//! `batcher/round.rs:262-270`); one that has already compacted the view's votes (the view is
//! certified) drops the second silently (`batcher/votes.rs`). Either way there is no evidence.
//! Here both votes are sent 1 ms apart, before any member certifies the view, so every member
//! must block: that shows the changed bytes reached the comparison.

use std::time::Duration;

use commonware_codec::Encode as _;
use commonware_consensus::simplex::types::Vote;
use commonware_consensus::types::View;
use commonware_p2p::{Recipients, Sender as _};
use commonware_runtime::{Clock as _, Runner as _};
use kestrel_consensus::key::VoteSignature;
use kestrel_consensus::scheme::Scheme;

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

fn malleations(sig: &VoteSignature) -> Vec<(&'static str, VoteSignature)> {
    let mut out = Vec::new();
    let mut s_plus_l = sig.clone();
    let mut carry = 0u16;
    for (b, l) in s_plus_l.0[MLDSA_SIG + 32..].iter_mut().zip(L) {
        let v = u16::from(*b) + u16::from(l) + carry;
        *b = v as u8;
        carry = v >> 8;
    }
    out.push(("Ed25519 S + L", s_plus_l));
    let used = usize::from(sig.0[MLDSA_SIG - 1]);
    if used < OMEGA {
        let mut padded = sig.clone();
        padded.0[MLDSA_SIG - (OMEGA + 4) + used] = 1;
        out.push(("ML-DSA hint padding", padded));
    }
    let mut flipped = sig.clone();
    flipped.0[7] ^= 1;
    out.push(("flipped bit", flipped));
    out
}

#[test]
fn v10_same_subject_other_bytes_is_not_evidence() {
    let validators = Validators::equal(7);
    let probe = forge::notarize(&validators, M, &forge::proposal(EPOCH, 1, 0, b"probe"));
    let kinds = malleations(probe.attestation.signature.get().expect("signature")).len();
    for case in 0..kinds {
        runner(100 + case as u64, Duration::from_secs(300)).start(|context| async move {
            let mut sim = Sim::new(context, Validators::equal(7), Home::healthy(100)).await;
            let honest: Vec<usize> = (0..7).filter(|&i| i != M).collect();
            let mut channels = network::register(&sim.oracle, &sim.validators.keys[M]).await;
            for &i in &honest {
                sim.start(i).await;
            }
            sim.finalized(&honest, View::new(5)).await;

            // A view no member has certified yet but every member admits: with rotating terms
            // a vote is admitted up to the current view + 1 (CW `simplex/mod.rs:753`).
            let view = honest
                .iter()
                .map(|&i| sim.last_finalized(i).get())
                .min()
                .expect("members")
                + 2;
            let proposal = forge::proposal(EPOCH, view, view - 1, b"M's subject");
            let genuine = forge::notarize(&sim.validators, M, &proposal);
            let (name, other) =
                malleations(genuine.attestation.signature.get().expect("signature"))
                    .swap_remove(case);
            let mut changed = genuine.clone();
            changed.attestation.signature = other.into();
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

            let blocked = sim.oracle.blocked().await.expect("blocked");
            let m_key = sim.validators.keys[M].clone();
            for &i in &honest {
                assert!(
                    sim.reporter(i).faults.lock().is_empty(),
                    "{name}: member {i} raised equivocation evidence"
                );
            }
            // Sent 1 ms apart, both votes reach every member before the view is certified, so
            // every member compares the bytes and blocks.
            for &i in &honest {
                assert!(
                    blocked.contains(&(sim.validators.keys[i].clone(), m_key.clone())),
                    "{name}: member {i} did not compare the changed bytes"
                );
            }
            sim.check(&[M]);
        });
    }
}
