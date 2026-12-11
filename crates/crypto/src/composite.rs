//! The RFC 10073 MLDSA44-Ed25519-SHA512 composite, suite `0x0001` (spec M1–M3, N1–N4).
//!
//! ML-DSA signing is deterministic for `vote` and `handshake`, and hedged for `tx` and
//! `payment-request` (decisions 0021 and 0023).
//! Ed25519 signs with `ed25519-dalek`, which wipes its keys on drop (Z1). Verification decodes
//! every field canonically, then requires both halves to verify. The pinned verifiers are RustCrypto
//! `ml-dsa` for ML-DSA-44 and `ed25519-consensus` (ZIP-215) for Ed25519.

use core::fmt;

use curve25519_dalek_ng::edwards::{CompressedEdwardsY, EdwardsPoint};
use curve25519_dalek_ng::scalar::Scalar;
use ed25519_dalek::Signer;
use getrandom::rand_core::TryCryptoRng;
use ml_dsa::{EncodedSignature, EncodedVerifyingKey, MlDsa44, Seed};
use sha2::{Digest, Sha512};
use zeroize::Zeroizing;

use crate::Error;
use crate::context::{CompositeContext, CompositeRole};

/// RFC 10073 §2.2 Prefix.
const PREFIX: &[u8; 32] = b"CompositeAlgorithmSignatures2025";
/// RFC 10073 §6 label for MLDSA44-Ed25519-SHA512, also passed to ML-DSA as its context.
pub(crate) const LABEL: &[u8] = b"COMPSIG-MLDSA44-Ed25519-SHA512";

pub(crate) const MLDSA_PK_LEN: usize = 1312;
pub(crate) const MLDSA_SIG_LEN: usize = 2420;
pub const PUBLIC_KEY_LEN: usize = MLDSA_PK_LEN + 32;
pub const SIGNATURE_LEN: usize = MLDSA_SIG_LEN + 64;
pub const PRIVATE_KEY_LEN: usize = 64;

/// What a composite key is for (spec C3). It is fixed when the key is built.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositePurpose {
    /// Signs `tx` and `payment-request`.
    AccountSpending,
    /// Signs `vote` and `handshake`.
    ValidatorConsensus,
}

impl CompositePurpose {
    pub const ALL: [Self; 2] = [Self::AccountSpending, Self::ValidatorConsensus];

    pub fn allows(self, role: CompositeRole) -> bool {
        use CompositeRole::*;
        match self {
            Self::AccountSpending => matches!(role, Tx | PaymentRequest),
            Self::ValidatorConsensus => matches!(role, Vote | Handshake),
        }
    }

    fn name(self) -> &'static str {
        match self {
            Self::AccountSpending => "account spending",
            Self::ValidatorConsensus => "validator consensus",
        }
    }
}

/// A composite private key: ξ ‖ Ed25519 seed (RFC 10073 §4), with its purpose. Both halves are
/// zeroized on drop by their own crates (`ml-dsa` and `ed25519-dalek` with `zeroize`).
pub struct CompositeSigningKey {
    mldsa: ml_dsa::SigningKey<MlDsa44>,
    ed: ed25519_dalek::SigningKey,
    purpose: CompositePurpose,
    public: CompositePublicKey,
}

impl CompositeSigningKey {
    /// RFC 10073 DeserializePrivateKey: ξ (32) ‖ Ed25519 seed (32).
    pub fn from_bytes(
        sk: &[u8; PRIVATE_KEY_LEN],
        purpose: CompositePurpose,
    ) -> Result<Self, Error> {
        let mut xi = Zeroizing::new(Seed::default());
        xi.copy_from_slice(&sk[..32]);
        let mut seed = Zeroizing::new([0u8; 32]);
        seed.copy_from_slice(&sk[32..]);
        let mldsa = ml_dsa::SigningKey::<MlDsa44>::from_seed(&xi);
        let ed = ed25519_dalek::SigningKey::from_bytes(&seed);
        let mut public = [0u8; PUBLIC_KEY_LEN];
        public[..MLDSA_PK_LEN].copy_from_slice(&mldsa.expanded_key().verifying_key().encode());
        public[MLDSA_PK_LEN..].copy_from_slice(ed.verifying_key().as_bytes());
        let public = CompositePublicKey::from_bytes(&public)?;
        Ok(Self {
            mldsa,
            ed,
            purpose,
            public,
        })
    }

    /// RFC 10073 SerializePrivateKey, for the signer record's KEY field.
    pub fn to_bytes(&self) -> Zeroizing<[u8; PRIVATE_KEY_LEN]> {
        let mut out = Zeroizing::new([0u8; PRIVATE_KEY_LEN]);
        out[..32].copy_from_slice(self.mldsa.as_seed());
        out[32..].copy_from_slice(self.ed.as_bytes());
        out
    }

    pub fn purpose(&self) -> CompositePurpose {
        self.purpose
    }

    pub fn public_key(&self) -> CompositePublicKey {
        self.public.clone()
    }

    /// RFC 10073 §3.2 Sign (M1): deterministic ML-DSA for the consensus key's roles (`vote`,
    /// `handshake`), hedged for the account roles (`tx`, `payment-request`).
    pub fn sign(&self, ctx: &CompositeContext, msg: &[u8]) -> Result<[u8; SIGNATURE_LEN], Error> {
        let hedged = matches!(
            ctx.role(),
            CompositeRole::Tx | CompositeRole::PaymentRequest
        );
        self.sign_with(ctx, msg, hedged.then_some(&mut getrandom::SysRng))
    }

    /// Deterministic ML-DSA for every role, so published vectors stay reproducible (M2).
    #[cfg(test)]
    pub(crate) fn sign_deterministic(
        &self,
        ctx: &CompositeContext,
        msg: &[u8],
    ) -> Result<[u8; SIGNATURE_LEN], Error> {
        self.sign_with(ctx, msg, None::<&mut getrandom::SysRng>)
    }

    /// Test fixture only (feature `test-hedged-vote`): `sign` with hedged ML-DSA under any role
    /// the key allows, `vote` included, drawing from `rng`. The simulation uses it to send two
    /// valid signatures over one vote subject (consensus spec V10). Release builds refuse the
    /// feature (lib.rs).
    #[cfg(feature = "test-hedged-vote")]
    pub fn sign_hedged_for_test<R: TryCryptoRng + ?Sized>(
        &self,
        ctx: &CompositeContext,
        msg: &[u8],
        rng: &mut R,
    ) -> Result<[u8; SIGNATURE_LEN], Error> {
        self.sign_with(ctx, msg, Some(rng))
    }

    /// Hedged ML-DSA draws its randomness from `rng`; `None` signs deterministically. A failed
    /// draw is an error, never a fallback (M1).
    pub(crate) fn sign_with<R: TryCryptoRng + ?Sized>(
        &self,
        ctx: &CompositeContext,
        msg: &[u8],
        rng: Option<&mut R>,
    ) -> Result<[u8; SIGNATURE_LEN], Error> {
        if !self.purpose.allows(ctx.role()) {
            return Err(Error::KeyPurpose {
                purpose: self.purpose.name(),
                role: ctx.role().name(),
            });
        }
        let mp = m_prime(LABEL, ctx.as_bytes(), msg);
        let mut out = [0u8; SIGNATURE_LEN];
        out[..MLDSA_SIG_LEN].copy_from_slice(&self.mldsa_sign(&mp, rng)?);
        out[MLDSA_SIG_LEN..].copy_from_slice(&self.ed.sign(&mp).to_bytes());
        Ok(out)
    }

    pub(crate) fn mldsa_sign<R: TryCryptoRng + ?Sized>(
        &self,
        m_prime: &[u8],
        rng: Option<&mut R>,
    ) -> Result<EncodedSignature<MlDsa44>, Error> {
        let key = self.mldsa.expanded_key();
        let sig = match rng {
            Some(rng) => key.sign_randomized(m_prime, LABEL, rng),
            None => key.sign_deterministic(m_prime, LABEL),
        };
        sig.map(|s| s.encode()).map_err(|_| Error::MlDsaSign)
    }

    #[cfg(test)]
    pub(crate) fn ed_seed(&self) -> &[u8; 32] {
        self.ed.as_bytes()
    }
}

impl fmt::Debug for CompositeSigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("CompositeSigningKey([redacted])")
    }
}

/// A canonically decoded composite public key (N1, N3).
#[derive(Clone)]
pub struct CompositePublicKey {
    mldsa: ml_dsa::VerifyingKey<MlDsa44>,
    ed: ed25519_consensus::VerificationKey,
    bytes: [u8; PUBLIC_KEY_LEN],
}

impl CompositePublicKey {
    /// Decodes ML-DSA-44 pk ‖ Ed25519 A. A must be canonical and not of small order.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        let bytes: [u8; PUBLIC_KEY_LEN] = exact(bytes, "composite public key")?;
        let mldsa = decode_mldsa_pk(&bytes[..MLDSA_PK_LEN])?;
        let ed = decode_ed25519_key(&bytes[MLDSA_PK_LEN..])?;
        Ok(Self { mldsa, ed, bytes })
    }

    pub fn as_bytes(&self) -> &[u8; PUBLIC_KEY_LEN] {
        &self.bytes
    }

    /// RFC 10073 §3.3 Verify under a Kestrel context (M3).
    pub fn verify(&self, ctx: &CompositeContext, msg: &[u8], sig: &[u8]) -> Result<(), Error> {
        self.verify_ctx(ctx.as_bytes(), msg, sig)
    }

    /// Verify with any context of at most 255 bytes. Only the RFC vectors and the differential
    /// tests need this, so it exists only in test builds (M3).
    #[cfg(test)]
    pub(crate) fn verify_raw(&self, ctx: &[u8], msg: &[u8], sig: &[u8]) -> Result<(), Error> {
        self.verify_ctx(ctx, msg, sig)
    }

    fn verify_ctx(&self, ctx: &[u8], msg: &[u8], sig: &[u8]) -> Result<(), Error> {
        if ctx.len() > 255 {
            return Err(Error::Length {
                what: "context",
                expected: 255,
                actual: ctx.len(),
            });
        }
        let sig: [u8; SIGNATURE_LEN] = exact(sig, "composite signature")?;
        let mldsa_sig = decode_mldsa_sig(&sig[..MLDSA_SIG_LEN])?;
        let ed_sig = decode_ed25519_sig(&sig[MLDSA_SIG_LEN..])?;
        let mp = m_prime(LABEL, ctx, msg);
        if !self.mldsa.verify_with_context(&mp, LABEL, &mldsa_sig) {
            return Err(Error::MlDsaRejected);
        }
        self.ed
            .verify(&ed_sig, &mp)
            .map_err(|_| Error::Ed25519Rejected)
    }
}

impl fmt::Debug for CompositePublicKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "CompositePublicKey(")?;
        self.bytes[MLDSA_PK_LEN..]
            .iter()
            .try_for_each(|b| write!(f, "{b:02x}"))?;
        write!(f, ")")
    }
}

impl PartialEq for CompositePublicKey {
    fn eq(&self, other: &Self) -> bool {
        self.bytes == other.bytes
    }
}

impl Eq for CompositePublicKey {}

/// M' = Prefix ‖ Label ‖ u8(len(ctx)) ‖ ctx ‖ SHA-512(M). Callers keep ctx at most 255 bytes.
pub(crate) fn m_prime(label: &[u8], ctx: &[u8], msg: &[u8]) -> Vec<u8> {
    let mut mp = Vec::with_capacity(PREFIX.len() + label.len() + 1 + ctx.len() + 64);
    mp.extend_from_slice(PREFIX);
    mp.extend_from_slice(label);
    mp.push(ctx.len() as u8);
    mp.extend_from_slice(ctx);
    mp.extend_from_slice(&Sha512::digest(msg));
    mp
}

/// N3: `pkDecode`, then `pkEncode` must give back the input.
pub(crate) fn decode_mldsa_pk(enc: &[u8]) -> Result<ml_dsa::VerifyingKey<MlDsa44>, Error> {
    let enc = EncodedVerifyingKey::<MlDsa44>::try_from(enc).map_err(|_| Error::Length {
        what: "ML-DSA-44 public key",
        expected: MLDSA_PK_LEN,
        actual: enc.len(),
    })?;
    let vk = ml_dsa::VerifyingKey::<MlDsa44>::decode(&enc);
    if vk.encode() != enc {
        return Err(Error::MlDsaKeyEncoding);
    }
    Ok(vk)
}

/// N4: `sigDecode` (hint and norm checks), then `sigEncode` must give back the input.
pub(crate) fn decode_mldsa_sig(enc: &[u8]) -> Result<ml_dsa::Signature<MlDsa44>, Error> {
    let enc = EncodedSignature::<MlDsa44>::try_from(enc).map_err(|_| Error::Length {
        what: "ML-DSA-44 signature",
        expected: MLDSA_SIG_LEN,
        actual: enc.len(),
    })?;
    let sig = ml_dsa::Signature::<MlDsa44>::decode(&enc).ok_or(Error::MlDsaSignatureEncoding)?;
    if sig.encode() != enc {
        return Err(Error::MlDsaSignatureEncoding);
    }
    Ok(sig)
}

/// N1: A must be canonical and not of small order; one decompression serves both checks.
pub(crate) fn decode_ed25519_key(a: &[u8]) -> Result<ed25519_consensus::VerificationKey, Error> {
    let (bytes, point) = canonical_point(a, "A")?;
    if point.is_small_order() {
        return Err(Error::SmallOrderKey);
    }
    ed25519_consensus::VerificationKey::try_from(bytes).map_err(|_| Error::NonCanonicalPoint("A"))
}

/// N2: R must be canonical and S < L. ZIP-215 verification follows in the caller.
pub(crate) fn decode_ed25519_sig(sig: &[u8]) -> Result<ed25519_consensus::Signature, Error> {
    let sig: [u8; 64] = exact(sig, "Ed25519 signature")?;
    canonical_point(&sig[..32], "R")?;
    let s: [u8; 32] = exact(&sig[32..], "Ed25519 S")?;
    if Scalar::from_canonical_bytes(s).is_none() {
        return Err(Error::ScalarNotReduced);
    }
    Ok(ed25519_consensus::Signature::from(sig))
}

/// N1, N2: the point must decompress, and re-compressing it must give back exactly the input.
fn canonical_point(enc: &[u8], which: &'static str) -> Result<([u8; 32], EdwardsPoint), Error> {
    let bytes: [u8; 32] = exact(enc, which)?;
    match CompressedEdwardsY(bytes).decompress() {
        Some(p) if p.compress().to_bytes() == bytes => Ok((bytes, p)),
        _ => Err(Error::NonCanonicalPoint(which)),
    }
}

fn exact<const N: usize>(b: &[u8], what: &'static str) -> Result<[u8; N], Error> {
    b.try_into().map_err(|_| Error::Length {
        what,
        expected: N,
        actual: b.len(),
    })
}

#[cfg(test)]
#[path = "composite_tests.rs"]
pub(crate) mod tests;

#[cfg(test)]
#[path = "composite_sign_tests.rs"]
mod sign_tests;
