//! The validator's network identity (handshake spec I1–I3, B2): `ValidatorKey` verifies, and
//! `HandshakeSigner` signs, a composite signature under role `handshake` and the process chain.
//! CW's SAKE calls both with an empty namespace and its 32-byte transcript summary.

use std::sync::{Arc, OnceLock};

use commonware_cryptography::Signer;
use commonware_math::algebra::Random;
use commonware_utils::union_unique;
use kestrel_crypto::composite::{
    CompositePurpose, CompositeSigningKey, PRIVATE_KEY_LEN, SIGNATURE_LEN,
};
use kestrel_crypto::context::{ChainId, CompositeContext, CompositeRole};
use rand_core::CryptoRng;

use crate::key::{ValidatorKey, VoteSignature};

/// The interim transport's suite label (B2): S3's label names its hybrid KEM instead.
const INTERIM_SUITE: &[u8] = b"x25519/sake-v1/cups-v1/chacha20poly1305";

static PROCESS_CHAIN: OnceLock<ChainId> = OnceLock::new();

/// Why the process chain was not set (I3).
#[derive(Debug, PartialEq, Eq)]
pub enum ChainError {
    /// The all-zero chain ID, which no genesis hashes to, is reserved for unset (I2).
    Zero,
    /// Another chain is already this process's.
    Other,
    /// The process chain is not set yet.
    Unset,
    /// The key is not a validator consensus key.
    Purpose,
}

/// I3: sets the chain this process's identity signs and verifies under, once. Setting the same
/// chain again succeeds; another chain, or all zeros, is refused.
pub fn set_process_chain(chain: ChainId) -> Result<(), ChainError> {
    if chain.0 == [0; 32] {
        return Err(ChainError::Zero);
    }
    let set = PROCESS_CHAIN.get_or_init(|| chain);
    if set.0 == chain.0 {
        Ok(())
    } else {
        Err(ChainError::Other)
    }
}

/// The process chain, once set.
pub fn process_chain() -> Option<ChainId> {
    PROCESS_CHAIN.get().copied()
}

/// The handshake context under `chain`.
fn context(chain: &ChainId) -> CompositeContext {
    CompositeContext::new(CompositeRole::Handshake, chain)
}

/// B2: the interim transport's p2p namespace, ctx(handshake, chain_id) ‖ its suite label.
pub fn interim_namespace(chain: &ChainId) -> Vec<u8> {
    let mut namespace = context(chain).as_bytes().to_vec();
    namespace.extend_from_slice(INTERIM_SUITE);
    namespace
}

/// I1: a handshake-role composite signature over `union_unique(namespace, msg)` under the
/// process chain. Anything else, or an unset chain, is false.
pub(crate) fn verify(
    key: &ValidatorKey,
    namespace: &[u8],
    msg: &[u8],
    sig: &VoteSignature,
) -> bool {
    let Some(chain) = process_chain() else {
        return false;
    };
    key.composite()
        .verify(&context(&chain), &union_unique(namespace, msg), &sig.0)
        .is_ok()
}

/// I2: CW's `Signer` over the validator's consensus key, for role `handshake` only.
#[derive(Clone)]
pub struct HandshakeSigner {
    key: Arc<CompositeSigningKey>,
    public: ValidatorKey,
}

impl HandshakeSigner {
    /// The node's handshake signer. Refused until the process chain is set (I3), and for a key
    /// that is not a validator consensus key.
    pub fn new(key: CompositeSigningKey) -> Result<Self, ChainError> {
        process_chain().ok_or(ChainError::Unset)?;
        if key.purpose() != CompositePurpose::ValidatorConsensus {
            return Err(ChainError::Purpose);
        }
        Ok(Self::of(key))
    }

    fn of(key: CompositeSigningKey) -> Self {
        let public = key.public_key().into();
        Self {
            key: Arc::new(key),
            public,
        }
    }
}

impl Random for HandshakeSigner {
    /// CW's test constructor (no Kestrel path calls it): a fresh key from `rng`.
    fn random(mut rng: impl CryptoRng) -> Self {
        loop {
            let mut seed = zeroize::Zeroizing::new([0u8; PRIVATE_KEY_LEN]);
            rng.fill_bytes(seed.as_mut());
            if let Ok(key) =
                CompositeSigningKey::from_bytes(&seed, CompositePurpose::ValidatorConsensus)
            {
                return Self::of(key);
            }
        }
    }
}

impl Signer for HandshakeSigner {
    type Signature = VoteSignature;
    type PublicKey = ValidatorKey;

    fn public_key(&self) -> ValidatorKey {
        self.public.clone()
    }

    /// Deterministic (crypto spec M1). Under the all-zero chain while none is set, which I3
    /// refuses as a process chain, so such a signature verifies nowhere. The role is checked
    /// at construction, so signing cannot fail; were it to, the zero signature verifies nowhere.
    fn sign(&self, namespace: &[u8], msg: &[u8]) -> VoteSignature {
        let chain = process_chain().unwrap_or(ChainId([0; 32]));
        let sig = self
            .key
            .sign(&context(&chain), &union_unique(namespace, msg))
            .unwrap_or([0; SIGNATURE_LEN]);
        VoteSignature(sig)
    }
}
