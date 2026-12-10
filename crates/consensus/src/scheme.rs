//! Patch 2: the post-quantum, stake-weighted certificate scheme (spec V1–V8, W2, W4).
//!
//! `CommitteeVerifier` does all of the checking and is what wallets use. `Scheme` adds this
//! node's signing key and is built only from an `AdmittedCommittee` (W1).

use std::sync::Arc;

use commonware_consensus::simplex::scheme::Namespace;
use commonware_consensus::simplex::types::Subject;
use commonware_cryptography::Digest;
use commonware_cryptography::certificate::{
    self, AssemblyError, Attestation, Membership, Signers, Subject as _, Verification,
};
use commonware_parallel::Strategy;
use commonware_utils::iter::NonEmpty;
use commonware_utils::ordered::{Quorum as _, Set};
use commonware_utils::{Faults as _, N3f1, Participant, union_unique};
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};
use kestrel_crypto::context::{ChainId, CompositeContext, CompositeRole};
use kestrel_crypto::id::message_id;
use rand_core::CryptoRng;

use crate::certificate::{Certificate, max_certificate_size};
use crate::committee::{AdmittedCommittee, Committee, MAX_RECORD_MEMBERS};
use crate::key::{ValidatorKey, VoteSignature};

/// The Simplex namespace (spec "Simplex namespace").
pub const NAMESPACE: &[u8] = b"KESTREL_SIMPLEX";

#[cfg(test)]
thread_local! {
    static SIGNATURE_CHECKS: core::cell::Cell<usize> = const { core::cell::Cell::new(0) };
}

/// Runs `f` and returns its result with the number of signatures this thread checked meanwhile.
#[cfg(test)]
pub(crate) fn signature_checks_during<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = SIGNATURE_CHECKS.with(core::cell::Cell::get);
    let out = f();
    (out, SIGNATURE_CHECKS.with(core::cell::Cell::get) - before)
}

/// The weighted verifier shared by validators and wallets (V1). Cheap to clone.
#[derive(Clone, Debug)]
pub struct CommitteeVerifier(Arc<Inner>);

#[derive(Debug)]
struct Inner {
    ctx: CompositeContext,
    namespace: Namespace,
    participants: Set<ValidatorKey>,
    weights: Vec<u64>,
    quorum: u128,
}

impl CommitteeVerifier {
    /// Builds the verifier for any E3-valid committee record; no W1 admission (V1).
    pub fn new(chain_id: &ChainId, committee: &Committee) -> Self {
        let members = committee.members();
        Self(Arc::new(Inner {
            ctx: CompositeContext::new(CompositeRole::Vote, chain_id),
            namespace: Namespace::new(NAMESPACE),
            // The record's keys are strictly ascending (E3), so this keeps its order.
            participants: Set::from_iter_dedup(members.iter().map(|m| m.key.clone())),
            weights: members.iter().map(|m| m.weight).collect(),
            quorum: committee.quorum(),
        }))
    }

    /// C4's M: varint(len(kind namespace)) ‖ kind namespace ‖ subject.
    pub(crate) fn vote_message<D: Digest>(&self, subject: &Subject<'_, D>) -> Vec<u8> {
        union_unique(subject.namespace(&self.0.namespace), &subject.message())
    }

    /// V11: the vote's ID, crypto spec I1's `message_id(ctx(vote, chain_id), M)`. It depends on
    /// the subject only, never on signature bytes.
    pub fn vote_id<D: Digest>(&self, subject: &Subject<'_, D>) -> [u8; 32] {
        message_id(&self.0.ctx, &self.vote_message(subject))
    }

    /// V4 for one decoded signature: the signer is a member and both halves verify.
    fn verify_vote(&self, signer: Participant, msg: &[u8], sig: &VoteSignature) -> bool {
        #[cfg(test)]
        SIGNATURE_CHECKS.with(|c| c.set(c.get() + 1));
        let Some(key) = self.0.participants.key(signer) else {
            return false;
        };
        key.composite().verify(&self.0.ctx, msg, &sig.0).is_ok()
    }

    /// The summed weight of the signers, in u128 (W2).
    fn weight(&self, signers: impl Iterator<Item = Participant>) -> u128 {
        signers
            .filter_map(|s| self.0.weights.get(s.get() as usize))
            .map(|&w| u128::from(w))
            .sum()
    }

    fn n(&self) -> usize {
        self.0.participants.len()
    }
}

impl certificate::Verifier for CommitteeVerifier {
    type Subject<'a, D: Digest> = Subject<'a, D>;
    // Required by CW's Simplex bound; no Kestrel acceptance path uses it (V1).
    type Faults = N3f1;
    type PublicKey = ValidatorKey;
    type Certificate = Certificate;

    /// V5, cheapest checks first: bitmap length, signer count, weight, then every signature.
    fn verify_certificate<R: CryptoRng, D: Digest>(
        &self,
        _rng: &mut R,
        subject: Subject<'_, D>,
        certificate: &Certificate,
        _strategy: &impl Strategy,
    ) -> bool {
        let signers = &certificate.signers;
        if signers.len() != self.n() {
            return false;
        }
        let k = signers.count();
        if k == 0
            || k != certificate.signatures.len()
            || self.weight(signers.iter()) < self.0.quorum
        {
            return false;
        }
        let msg = self.vote_message(&subject);
        signers
            .iter()
            .zip(&certificate.signatures)
            .all(|(signer, sig)| self.verify_vote(signer, &msg, sig))
    }

    fn is_batchable() -> bool {
        false
    }

    fn max_certificate_size(participants: u32) -> usize {
        max_certificate_size(participants)
    }

    fn certificate_codec_config(&self) -> usize {
        self.n()
    }

    /// For trusted local storage. No committee record holds more than 128 members (E3), so
    /// this is the decoder's own ceiling.
    fn certificate_codec_config_unbounded() -> usize {
        MAX_RECORD_MEMBERS
    }
}

/// Why a `Scheme` could not be built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SchemeError {
    /// The signing key is not a `ValidatorConsensus` key (crypto spec C3).
    KeyPurpose(CompositePurpose),
}

impl core::fmt::Display for SchemeError {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::KeyPurpose(p) => write!(f, "vote key has purpose {p:?}, not ValidatorConsensus"),
        }
    }
}

impl std::error::Error for SchemeError {}

/// The consensus scheme: a `CommitteeVerifier` plus this node's vote key (V1, V2).
#[derive(Clone, Debug)]
pub struct Scheme {
    verifier: CommitteeVerifier,
    signer: Option<(Participant, Arc<CompositeSigningKey>)>,
}

impl Scheme {
    /// Builds the scheme for an admitted committee. A key outside the committee gives a scheme
    /// that verifies but never signs (V2).
    pub fn new(
        chain_id: &ChainId,
        committee: &AdmittedCommittee,
        key: CompositeSigningKey,
    ) -> Result<Self, SchemeError> {
        if key.purpose() != CompositePurpose::ValidatorConsensus {
            return Err(SchemeError::KeyPurpose(key.purpose()));
        }
        let verifier = CommitteeVerifier::new(chain_id, committee.committee());
        let index = verifier.0.participants.index(&key.public_key().into());
        Ok(Self {
            verifier,
            signer: index.map(|i| (i, Arc::new(key))),
        })
    }

    pub fn verifier(&self) -> &CommitteeVerifier {
        &self.verifier
    }
}

/// Test fixture only (feature `test-hedged-vote`; consensus spec V10).
#[cfg(feature = "test-hedged-vote")]
impl Scheme {
    /// As `sign`, but with hedged ML-DSA drawn from `rng`: a second valid signature over one
    /// vote subject, with other bytes. Release builds refuse the feature (kestrel-crypto).
    pub fn sign_hedged_for_test<D: Digest, R: rand_core::TryCryptoRng + ?Sized>(
        &self,
        subject: Subject<'_, D>,
        rng: &mut R,
    ) -> Option<Attestation<Self>> {
        let (index, key) = self.signer.as_ref()?;
        let msg = self.verifier.vote_message(&subject);
        let sig = key
            .sign_hedged_for_test(&self.verifier.0.ctx, &msg, rng)
            .ok()?;
        Some(Attestation {
            signer: *index,
            signature: VoteSignature(sig).into(),
        })
    }
}

impl certificate::Verifier for Scheme {
    type Subject<'a, D: Digest> = Subject<'a, D>;
    type Faults = N3f1;
    type PublicKey = ValidatorKey;
    type Certificate = Certificate;

    fn verify_certificate<R: CryptoRng, D: Digest>(
        &self,
        rng: &mut R,
        subject: Subject<'_, D>,
        certificate: &Certificate,
        strategy: &impl Strategy,
    ) -> bool {
        self.verifier
            .verify_certificate(rng, subject, certificate, strategy)
    }

    fn is_batchable() -> bool {
        CommitteeVerifier::is_batchable()
    }

    fn max_certificate_size(participants: u32) -> usize {
        CommitteeVerifier::max_certificate_size(participants)
    }

    fn certificate_codec_config(&self) -> usize {
        self.verifier.certificate_codec_config()
    }

    fn certificate_codec_config_unbounded() -> usize {
        CommitteeVerifier::certificate_codec_config_unbounded()
    }
}

impl certificate::Scheme for Scheme {
    type Signature = VoteSignature;

    fn me(&self) -> Option<Membership> {
        self.signer.as_ref().map(|(i, _)| Membership::Signer(*i))
    }

    fn participants(&self) -> &Set<ValidatorKey> {
        &self.verifier.0.participants
    }

    /// V2: C4's M, deterministic composite signing under ctx(vote, chain_id). `None` for a
    /// non-member, and if signing fails (it fails closed rather than sending a bad vote).
    fn sign<D: Digest>(&self, subject: Subject<'_, D>) -> Option<Attestation<Self>> {
        let (index, key) = self.signer.as_ref()?;
        let msg = self.verifier.vote_message(&subject);
        let sig = key.sign(&self.verifier.0.ctx, &msg).ok()?;
        Some(Attestation {
            signer: *index,
            signature: VoteSignature(sig).into(),
        })
    }

    /// V4.
    fn verify_attestation<R: CryptoRng, D: Digest>(
        &self,
        _rng: &mut R,
        subject: Subject<'_, D>,
        attestation: &Attestation<Self>,
        _strategy: &impl Strategy,
    ) -> bool {
        let Some(sig) = attestation.signature.get() else {
            return false;
        };
        let msg = self.verifier.vote_message(&subject);
        self.verifier.verify_vote(attestation.signer, &msg, sig)
    }

    /// V6: CW's `verify_then_assemble`, as for CW's non-batchable schemes.
    fn optimistic_assemble<'a, R, D, I, J>(
        &self,
        rng: &mut R,
        subject: Subject<'_, D>,
        pending: I,
        verified: J,
        strategy: &impl Strategy,
    ) -> Result<Certificate, Verification<Self>>
    where
        R: CryptoRng,
        D: Digest,
        I: IntoIterator<Item = Attestation<Self>>,
        I::IntoIter: ExactSizeIterator + Send,
        J: IntoIterator<Item = &'a Attestation<Self>>,
        J::IntoIter: Send,
    {
        certificate::verify_then_assemble::<Self, _, D, _, _>(
            self, rng, subject, pending, verified, strategy,
        )
    }

    /// V6: reject unknown and duplicate signers, sort by index, require weight ≥ Q. Does not
    /// verify signatures (CW's contract).
    fn assemble<I>(
        &self,
        attestations: NonEmpty<I>,
        _strategy: &impl Strategy,
    ) -> Result<Certificate, AssemblyError>
    where
        I: Iterator<Item = Attestation<Self>> + Send,
    {
        let n = self.verifier.n();
        let mut entries = Vec::new();
        for Attestation { signer, signature } in attestations {
            if signer.get() as usize >= n {
                return Err(AssemblyError::UnknownSigner(signer));
            }
            let sig = signature
                .get()
                .cloned()
                .ok_or(AssemblyError::MalformedSignature(signer))?;
            entries.push((signer, sig));
        }
        entries.sort_by_key(|(signer, _)| *signer);
        let (indices, signatures): (Vec<_>, Vec<_>) = entries.into_iter().unzip();
        let signers = Signers::new(n as u32, indices)?;
        if self.verifier.weight(signers.iter()) < self.verifier.0.quorum {
            // CW's error carries seat counts. Under W1, 2f + 1 seats is exactly the weight
            // quorum (W3), so this reports the equivalent seat numbers; the decision is by weight.
            return Err(AssemblyError::InsufficientAttestations(
                N3f1::quorum(n),
                signers.count() as u32,
            ));
        }
        Ok(Certificate {
            signers,
            signatures,
        })
    }

    fn is_attributable() -> bool {
        true
    }
}
