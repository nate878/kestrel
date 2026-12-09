//! The RFC 10073 MLDSA44-Ed25519-SHA512 composite, suite `0x0001` (spec M1–M3, N1–N4).
//!
//! Signing is deterministic in both halves (decisions 0003 and 0021). Verification decodes every
//! field canonically, then requires both halves to verify. The pinned verifiers are RustCrypto
//! `ml-dsa` for ML-DSA-44 and `ed25519-consensus` (ZIP-215) for Ed25519.

use core::fmt;

use curve25519_dalek_ng::edwards::CompressedEdwardsY;
use curve25519_dalek_ng::scalar::Scalar;
use ml_dsa::{EncodedSignature, EncodedVerifyingKey, MlDsa44, Seed};
use sha2::{Digest, Sha512};
use zeroize::{Zeroize, Zeroizing};

use crate::Error;
use crate::context::CompositeContext;

/// RFC 10073 §2.2 Prefix.
const PREFIX: &[u8; 32] = b"CompositeAlgorithmSignatures2025";
/// RFC 10073 §6 label for MLDSA44-Ed25519-SHA512, also passed to ML-DSA as its context.
pub(crate) const LABEL: &[u8] = b"COMPSIG-MLDSA44-Ed25519-SHA512";

pub(crate) const MLDSA_PK_LEN: usize = 1312;
pub(crate) const MLDSA_SIG_LEN: usize = 2420;
pub const PUBLIC_KEY_LEN: usize = MLDSA_PK_LEN + 32;
pub const SIGNATURE_LEN: usize = MLDSA_SIG_LEN + 64;
pub const PRIVATE_KEY_LEN: usize = 64;

/// A composite private key: ξ ‖ Ed25519 seed (RFC 10073 §4). Zeroized on drop.
pub struct CompositeSigningKey {
    mldsa: ml_dsa::SigningKey<MlDsa44>,
    ed: EdSigningKey,
}

/// `ed25519-consensus` zeroizes its key only on request; this wrapper does it on drop (Z1).
struct EdSigningKey(ed25519_consensus::SigningKey);

impl Drop for EdSigningKey {
    fn drop(&mut self) {
        self.0.zeroize();
    }
}

impl CompositeSigningKey {
    /// RFC 10073 DeserializePrivateKey: ξ (32) ‖ Ed25519 seed (32).
    pub fn from_bytes(sk: &[u8; PRIVATE_KEY_LEN]) -> Self {
        let mut xi = Zeroizing::new(Seed::default());
        xi.copy_from_slice(&sk[..32]);
        let mut seed = Zeroizing::new([0u8; 32]);
        seed.copy_from_slice(&sk[32..]);
        Self {
            mldsa: ml_dsa::SigningKey::from_seed(&xi),
            ed: EdSigningKey(ed25519_consensus::SigningKey::from(*seed)),
        }
    }

    /// RFC 10073 SerializePrivateKey, for the signer record's KEY field.
    pub fn to_bytes(&self) -> Zeroizing<[u8; PRIVATE_KEY_LEN]> {
        let mut out = Zeroizing::new([0u8; PRIVATE_KEY_LEN]);
        out[..32].copy_from_slice(self.mldsa.as_seed());
        out[32..].copy_from_slice(self.ed.0.as_bytes());
        out
    }

    pub fn public_key(&self) -> CompositePublicKey {
        let mldsa = self.mldsa.expanded_key().verifying_key();
        let ed = ed25519_consensus::VerificationKey::from(&self.ed.0);
        let mut bytes = [0u8; PUBLIC_KEY_LEN];
        bytes[..MLDSA_PK_LEN].copy_from_slice(&mldsa.encode());
        bytes[MLDSA_PK_LEN..].copy_from_slice(ed.as_bytes());
        CompositePublicKey { mldsa, ed, bytes }
    }

    /// RFC 10073 §3.2 Sign, with deterministic ML-DSA (rnd = {0}^32).
    pub fn sign(&self, ctx: &CompositeContext, msg: &[u8]) -> Result<[u8; SIGNATURE_LEN], Error> {
        let mp = m_prime(LABEL, ctx.as_bytes(), msg);
        let mut out = [0u8; SIGNATURE_LEN];
        out[..MLDSA_SIG_LEN].copy_from_slice(&self.mldsa_sign(&mp)?);
        out[MLDSA_SIG_LEN..].copy_from_slice(&self.ed.0.sign(&mp).to_bytes());
        Ok(out)
    }

    pub(crate) fn mldsa_sign(&self, m_prime: &[u8]) -> Result<EncodedSignature<MlDsa44>, Error> {
        let sig = self.mldsa.expanded_key().sign_deterministic(m_prime, LABEL);
        sig.map(|s| s.encode()).map_err(|_| Error::MlDsaSign)
    }

    #[cfg(test)]
    pub(crate) fn ed_seed(&self) -> &[u8; 32] {
        self.ed.0.as_bytes()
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
        self.verify_raw(ctx.as_bytes(), msg, sig)
    }

    /// Verify with any context of at most 255 bytes; only the RFC vectors need this.
    pub(crate) fn verify_raw(&self, ctx: &[u8], msg: &[u8], sig: &[u8]) -> Result<(), Error> {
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

/// N1: A must be canonical and not of small order.
pub(crate) fn decode_ed25519_key(a: &[u8]) -> Result<ed25519_consensus::VerificationKey, Error> {
    let a = canonical_point(a, "A")?;
    if a.decompress().is_none_or(|p| p.is_small_order()) {
        return Err(Error::SmallOrderKey);
    }
    ed25519_consensus::VerificationKey::try_from(a.to_bytes())
        .map_err(|_| Error::NonCanonicalPoint("A"))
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
fn canonical_point(enc: &[u8], which: &'static str) -> Result<CompressedEdwardsY, Error> {
    let bytes: [u8; 32] = exact(enc, which)?;
    let compressed = CompressedEdwardsY(bytes);
    match compressed.decompress() {
        Some(p) if p.compress().to_bytes() == bytes => Ok(compressed),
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
mod tests;
