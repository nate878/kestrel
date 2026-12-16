//! Tests for Patches 1 and 2 (spec W1–W5, V1–V11), and the fixtures they share.

mod certificate;
mod committee;
mod context;
mod finalization;
mod genesis;
mod handshake;
mod leader;
mod noncanonical;
mod scheme;
mod vectors;

use std::alloc::{GlobalAlloc, Layout, System};
use std::cell::Cell;
use std::sync::OnceLock;

use commonware_codec::Encode;
use commonware_consensus::simplex::types::{Proposal, Subject};
use commonware_consensus::types::{Epoch, Round, View};
use commonware_cryptography::certificate::{Attestation, Signers};
use commonware_cryptography::sha256::Digest as Sha256Digest;
use commonware_utils::Participant;
use commonware_utils::rng::TestRng;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};
use kestrel_crypto::context::{ChainId, CompositeContext, CompositeRole};

use crate::certificate::Certificate;
use crate::committee::{AdmittedCommittee, Committee, Member};
use crate::key::{ValidatorKey, VoteSignature};
use crate::scheme::{CommitteeVerifier, Scheme};

pub const CHAIN: ChainId = ChainId([0x4b; 32]);
pub const OTHER_CHAIN: ChainId = ChainId([0x4c; 32]);
/// Keys in the pool, enough for n = 13.
pub const POOL: usize = 13;

pub struct PoolKey {
    pub seed: [u8; 64],
    pub key: ValidatorKey,
}

/// `POOL` deterministic vote keys, sorted by public key, so pool index = committee index.
pub fn pool() -> &'static [PoolKey] {
    static POOL_KEYS: OnceLock<Vec<PoolKey>> = OnceLock::new();
    POOL_KEYS.get_or_init(|| {
        let mut keys: Vec<PoolKey> = (0..POOL as u8)
            .map(|i| {
                let seed = [i + 1; 64];
                let sk =
                    CompositeSigningKey::from_bytes(&seed, CompositePurpose::ValidatorConsensus)
                        .unwrap();
                PoolKey {
                    seed,
                    key: sk.public_key().into(),
                }
            })
            .collect();
        keys.sort_by(|a, b| a.key.cmp(&b.key));
        keys
    })
}

pub fn signing_key(i: usize) -> CompositeSigningKey {
    CompositeSigningKey::from_bytes(&pool()[i].seed, CompositePurpose::ValidatorConsensus).unwrap()
}

/// Members 0 .. weights.len() of the pool, with these weights.
pub fn members(weights: &[u64]) -> Vec<Member> {
    weights
        .iter()
        .zip(pool())
        .map(|(&weight, p)| Member {
            key: p.key.clone(),
            weight,
        })
        .collect()
}

pub fn committee(weights: &[u64]) -> Committee {
    Committee::new(members(weights)).unwrap()
}

pub fn verifier(weights: &[u64]) -> CommitteeVerifier {
    CommitteeVerifier::new(&CHAIN, &committee(weights))
}

/// The scheme of member `i` of an admitted committee with these weights.
pub fn scheme(weights: &[u64], i: usize) -> Scheme {
    let admitted = AdmittedCommittee::admit(members(weights)).unwrap();
    Scheme::new(&CHAIN, &admitted, signing_key(i)).unwrap()
}

pub fn proposal(epoch: u64, view: u64, payload: u8) -> Proposal<Sha256Digest> {
    Proposal::new(
        Round::new(Epoch::new(epoch), View::new(view)),
        View::new(view.saturating_sub(1)),
        Sha256Digest([payload; 32]),
    )
}

pub fn round(epoch: u64, view: u64) -> Round {
    Round::new(Epoch::new(epoch), View::new(view))
}

/// C4's M, framed here exactly as CW's `union_unique` (varint length; namespaces < 128 bytes).
pub fn vote_message(subject: &Subject<'_, Sha256Digest>) -> Vec<u8> {
    let (suffix, body): (&[u8], Vec<u8>) = match subject {
        Subject::Notarize { proposal } => (b"_NOTARIZE", proposal.encode().to_vec()),
        Subject::Nullify { round } => (b"_NULLIFY", round.encode().to_vec()),
        Subject::Finalize { proposal } => (b"_FINALIZE", proposal.encode().to_vec()),
    };
    let ns = [b"KESTREL_SIMPLEX".as_slice(), suffix].concat();
    let mut m = vec![ns.len() as u8];
    m.extend_from_slice(&ns);
    m.extend_from_slice(&body);
    m
}

/// Member `i`'s vote on `subject` under `chain`, signed directly with the composite key, so
/// tests can sign for committees no `Scheme` may be built for.
pub fn sign_as(i: usize, chain: &ChainId, subject: &Subject<'_, Sha256Digest>) -> VoteSignature {
    let ctx = CompositeContext::new(CompositeRole::Vote, chain);
    VoteSignature(signing_key(i).sign(&ctx, &vote_message(subject)).unwrap())
}

pub fn attestation(i: usize, sig: VoteSignature) -> Attestation<Scheme> {
    Attestation {
        signer: Participant::new(i as u32),
        signature: sig.into(),
    }
}

/// A well-formed certificate over n members signed by `signers` (ascending) on `subject`.
pub fn certificate(
    n: usize,
    signers: &[usize],
    subject: &Subject<'_, Sha256Digest>,
) -> Certificate {
    Certificate {
        signers: Signers::new(
            n as u32,
            signers.iter().map(|&i| Participant::new(i as u32)),
        )
        .unwrap(),
        signatures: signers
            .iter()
            .map(|&i| sign_as(i, &CHAIN, subject))
            .collect(),
    }
}

pub fn rng() -> TestRng {
    TestRng::new(7)
}

/// SplitMix64, for reproducible random committees and signer sets.
pub struct Mix(pub u64);

impl Mix {
    pub fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9e37_79b9_7f4a_7c15);
        let mut z = self.0;
        z = (z ^ (z >> 30)).wrapping_mul(0xbf58_476d_1ce4_e5b9);
        z = (z ^ (z >> 27)).wrapping_mul(0x94d0_49bb_1331_11eb);
        z ^ (z >> 31)
    }

    /// Uniform enough in lo ..= hi for tests.
    pub fn range(&mut self, lo: u64, hi: u64) -> u64 {
        lo + self.next() % (hi - lo + 1)
    }
}

/// Counts the bytes this thread allocates, so decoding tests can show they refuse bad input
/// before allocating (V7).
struct Counting;

thread_local! {
    static ALLOCATED: Cell<usize> = const { Cell::new(0) };
}

// SAFETY: every call forwards to `System` unchanged; the counter is a const-initialised
// thread-local `Cell`, which never allocates.
unsafe impl GlobalAlloc for Counting {
    unsafe fn alloc(&self, layout: Layout) -> *mut u8 {
        let _ = ALLOCATED.try_with(|a| a.set(a.get() + layout.size()));
        // SAFETY: the caller's contract for `alloc` is passed on unchanged.
        unsafe { System.alloc(layout) }
    }

    unsafe fn dealloc(&self, ptr: *mut u8, layout: Layout) {
        // SAFETY: the caller's contract for `dealloc` is passed on unchanged.
        unsafe { System.dealloc(ptr, layout) }
    }

    unsafe fn realloc(&self, ptr: *mut u8, layout: Layout, new_size: usize) -> *mut u8 {
        let _ = ALLOCATED.try_with(|a| a.set(a.get() + new_size));
        // SAFETY: the caller's contract for `realloc` is passed on unchanged.
        unsafe { System.realloc(ptr, layout, new_size) }
    }
}

#[global_allocator]
static GLOBAL: Counting = Counting;

/// Runs `f` and returns its result with the bytes this thread allocated meanwhile.
pub fn allocated_during<T>(f: impl FnOnce() -> T) -> (T, usize) {
    let before = ALLOCATED.with(Cell::get);
    let out = f();
    (out, ALLOCATED.with(Cell::get) - before)
}
