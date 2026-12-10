//! T14 (V5, V7): weighted acceptance in the running engine. Five non-members each send every
//! member one forged finalization of a block at view 1,000: signed with weight Q − 1, with a
//! bitmap one bit short (decodes, fails V5 step 1), with a bitmap one bit long (fails V7's
//! decoding bound), with an extra signature (k ≠ popcount, fails decoding), and with one bad
//! signature. Certificates are
//! admitted from any view ahead (CW `simplex/mod.rs:868`), so each is checked, not skipped.
//! Every member must reject every one: it blocks the sender (CW's batcher, on a decoding error
//! or a failed verification) and never reports or acts on the block.

use std::time::Duration;

use commonware_codec::Encode as _;
use commonware_consensus::simplex::types::{Certificate as Message, Finalization};
use commonware_consensus::types::View;
use commonware_cryptography::certificate::Signers;
use commonware_p2p::{Recipients, Sender as _};
use commonware_runtime::{Clock as _, Runner as _};
use commonware_utils::Participant;
use kestrel_consensus::certificate::Certificate;
use kestrel_consensus::key::VoteSignature;
use kestrel_consensus::scheme::Scheme;

use crate::committee::{Validators, outsider};
use crate::forge;
use crate::harness::{EPOCH, Sim, runner};
use crate::ledger::D;
use crate::network::{self, Home};

/// n = 7, W = 25, Q = 17: the four weight-4 members sum to exactly Q − 1 = 16.
const WEIGHTS: [u64; 7] = [4, 4, 4, 4, 3, 3, 3];
const FAKE_VIEW: u64 = 1_000;

/// The certificate-channel bytes of `certificate` as a finalization of `proposal`.
fn message(
    proposal: &commonware_consensus::simplex::types::Proposal<D>,
    certificate: Certificate,
) -> Vec<u8> {
    Message::<Scheme, D>::Finalization(Finalization {
        proposal: proposal.clone(),
        certificate,
    })
    .encode()
    .to_vec()
}

/// The five forgeries, each a finalization of `proposal`.
fn forgeries(
    validators: &Validators,
    proposal: &commonware_consensus::simplex::types::Proposal<D>,
) -> Vec<(&'static str, Vec<u8>)> {
    let n = validators.n() as u32;
    let sign = |i: usize| -> VoteSignature {
        forge::finalize(validators, i, proposal)
            .attestation
            .signature
            .get()
            .expect("signature")
            .clone()
    };
    let certificate = |members: &[usize], bit_count: u32| Certificate {
        signers: Signers::new(
            bit_count,
            members.iter().map(|&i| Participant::new(i as u32)),
        )
        .expect("signers"),
        signatures: members.iter().map(|&i| sign(i)).collect(),
    };
    let heavy: Vec<usize> = (0..7).filter(|&i| validators.weights[i] == 4).collect();
    assert_eq!(
        validators.weight_of(heavy.iter().copied()),
        validators.committee().quorum() - 1
    );
    let quorum: Vec<usize> = (0..5).collect();
    assert!(validators.weight_of(quorum.iter().copied()) >= validators.committee().quorum());

    let below_quorum = certificate(&heavy, n);
    let short_bitmap = certificate(&quorum, n - 1);
    let long_bitmap = certificate(&quorum, n + 1);
    let mut extra_signature = certificate(&quorum, n);
    extra_signature.signatures.push(sign(5));
    let mut bad_signature = certificate(&quorum, n);
    bad_signature.signatures[2].0[100] ^= 1;
    vec![
        ("weight Q - 1", message(proposal, below_quorum)),
        ("bitmap length n - 1", message(proposal, short_bitmap)),
        ("bitmap length n + 1", message(proposal, long_bitmap)),
        ("extra signature", message(proposal, extra_signature)),
        ("one bad signature", message(proposal, bad_signature)),
    ]
}

#[test]
fn t14_forged_certificates_rejected() {
    runner(141, Duration::from_secs(300)).start(|context| async move {
        let validators = Validators::new(&WEIGHTS, 0);
        let injectors: Vec<_> = (0..5).map(outsider).collect();
        let proposal = forge::proposal(EPOCH, FAKE_VIEW, FAKE_VIEW - 1, b"forged");
        let forged = forgeries(&validators, &proposal);

        // Control: the same proposal with a genuine quorum certificate verifies (V5).
        let genuine = forge::finalization(&validators, 0..5, &proposal);
        assert!(genuine.verify(
            &mut commonware_utils::test_rng(),
            &validators.verifier(),
            &commonware_parallel::Sequential
        ));

        let mut sim =
            Sim::with_outsiders(context, validators, Home::healthy(141), &injectors).await;
        sim.start_all().await;
        let all: Vec<usize> = (0..7).collect();
        sim.finalized(&all, View::new(5)).await;

        for ((_, bytes), injector) in forged.iter().zip(&injectors) {
            let channels = network::register(&sim.oracle, injector).await;
            for (j, member) in sim.validators.keys.iter().enumerate() {
                sim.oracle
                    .add_link(injector.clone(), member.clone(), sim.profile.link(j, j))
                    .await
                    .expect("link");
            }
            sim.context.sleep(Duration::from_millis(10)).await;
            let (mut sender, _) = channels.certificate;
            let members = Recipients::Some(sim.validators.keys.clone());
            let sent = sender.send(members, bytes.clone(), false);
            assert_eq!(sent.len(), 7, "the forgery reaches every member");
        }
        sim.finalized(&all, View::new(20)).await;

        let blocked = sim.oracle.blocked().await.expect("blocked");
        for ((name, _), injector) in forged.iter().zip(&injectors) {
            for (i, member) in sim.validators.keys.iter().enumerate() {
                assert!(
                    blocked.contains(&(member.clone(), injector.clone())),
                    "member {i} did not reject the forgery with {name}"
                );
            }
        }
        for i in all {
            assert!(
                !sim.reporter(i)
                    .finalizations
                    .lock()
                    .contains_key(&View::new(FAKE_VIEW)),
                "member {i} accepted a forged finalization"
            );
        }
        sim.check(&[]);
    });
}
