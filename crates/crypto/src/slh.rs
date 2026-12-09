//! SLH-DSA-SHA2-128s for offline keys, suite `0x0101` (spec H1, H2).
//!
//! FIPS 205 pure mode with the Kestrel context. Signing uses the deterministic variant,
//! opt_rand = PK.seed (decision 0021). SLH-DSA has no alternative encodings: every signature byte
//! is a hash value, so verification needs only exact lengths.

use core::fmt;

use slh_dsa::Sha2_128s;

use crate::Error;
use crate::context::SlhContext;

pub const PUBLIC_KEY_LEN: usize = 32;
pub const SIGNATURE_LEN: usize = 7856;
/// SK.seed ‖ SK.prf ‖ PK.seed, the inputs to `slh_keygen_internal` (FIPS 205, Algorithm 18).
pub const KEY_SEED_LEN: usize = 48;

/// An SLH-DSA private key. `slh-dsa` zeroizes SK.seed and SK.prf on drop.
pub struct SlhSigningKey(slh_dsa::SigningKey<Sha2_128s>);

impl SlhSigningKey {
    /// FIPS 205 `slh_keygen_internal(SK.seed, SK.prf, PK.seed)`.
    pub fn from_seed(seed: &[u8; KEY_SEED_LEN]) -> Self {
        Self(slh_dsa::SigningKey::slh_keygen_internal(
            &seed[..16],
            &seed[16..32],
            &seed[32..],
        ))
    }

    pub fn public_key(&self) -> SlhPublicKey {
        SlhPublicKey(self.0.as_ref().clone())
    }

    /// FIPS 205 `slh_sign` (Algorithm 22), deterministic variant.
    pub fn sign(&self, ctx: &SlhContext, msg: &[u8]) -> Result<[u8; SIGNATURE_LEN], Error> {
        let sig = self.0.try_sign_with_context(msg, ctx.as_bytes(), None);
        let sig = sig.map_err(|_| Error::SlhSign)?.to_bytes();
        let mut out = [0u8; SIGNATURE_LEN];
        out.copy_from_slice(&sig);
        Ok(out)
    }
}

impl fmt::Debug for SlhSigningKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("SlhSigningKey([redacted])")
    }
}

/// An SLH-DSA public key: PK.seed ‖ PK.root.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlhPublicKey(slh_dsa::VerifyingKey<Sha2_128s>);

impl SlhPublicKey {
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, Error> {
        slh_dsa::VerifyingKey::try_from(bytes)
            .map(Self)
            .map_err(|_| Error::Length {
                what: "SLH-DSA public key",
                expected: PUBLIC_KEY_LEN,
                actual: bytes.len(),
            })
    }

    pub fn as_bytes(&self) -> [u8; PUBLIC_KEY_LEN] {
        let mut out = [0u8; PUBLIC_KEY_LEN];
        out.copy_from_slice(&self.0.to_bytes());
        out
    }

    /// FIPS 205 `slh_verify` (Algorithm 24) under a Kestrel context.
    pub fn verify(&self, ctx: &SlhContext, msg: &[u8], sig: &[u8]) -> Result<(), Error> {
        self.verify_raw(ctx.as_bytes(), msg, sig)
    }

    /// Verify with any context of at most 255 bytes; only the ACVP vectors need this.
    pub(crate) fn verify_raw(&self, ctx: &[u8], msg: &[u8], sig: &[u8]) -> Result<(), Error> {
        if sig.len() != SIGNATURE_LEN {
            return Err(Error::Length {
                what: "SLH-DSA signature",
                expected: SIGNATURE_LEN,
                actual: sig.len(),
            });
        }
        let sig = slh_dsa::Signature::<Sha2_128s>::try_from(sig).map_err(|_| Error::SlhRejected)?;
        self.0
            .try_verify_with_context(msg, ctx, &sig)
            .map_err(|_| Error::SlhRejected)
    }
}

#[cfg(test)]
#[path = "slh_tests.rs"]
mod tests;
