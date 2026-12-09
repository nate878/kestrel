//! Errors. Every decode or verification failure names the check that failed (spec, Failure handling).

use core::fmt;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Error {
    /// An input had the wrong length.
    Length {
        what: &'static str,
        expected: usize,
        actual: usize,
    },
    /// An Ed25519 point (`"A"` or `"R"`) is not a canonical encoding of a curve point (N1, N2).
    NonCanonicalPoint(&'static str),
    /// The Ed25519 public key is a small-order point (N1).
    SmallOrderKey,
    /// The Ed25519 S is not below L (N2).
    ScalarNotReduced,
    /// The ML-DSA-44 public key does not re-encode to its input (N3).
    MlDsaKeyEncoding,
    /// The ML-DSA-44 signature fails `sigDecode` or does not re-encode to its input (N4).
    MlDsaSignatureEncoding,
    /// The ML-DSA-44 half does not verify.
    MlDsaRejected,
    /// The Ed25519 half does not verify.
    Ed25519Rejected,
    /// FIPS 204 signing refused its input; unreachable with Kestrel's fixed label.
    MlDsaSign,
    /// The SLH-DSA signature does not verify (H2).
    SlhRejected,
    /// FIPS 205 signing refused its input; unreachable with Kestrel's contexts.
    SlhSign,
    /// The phrase is not 24 English BIP-39 words with a valid checksum (K1); names the reason.
    Phrase(&'static str),
    /// HKDF refused the output length; unreachable with Kestrel's key sizes.
    Kdf,
}

impl Error {
    /// A short, stable name for the failed check, used in logs and in the published vectors.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::Length { .. } => "length",
            Self::NonCanonicalPoint("A") => "non-canonical A",
            Self::NonCanonicalPoint(_) => "non-canonical R",
            Self::SmallOrderKey => "small-order A",
            Self::ScalarNotReduced => "S not reduced",
            Self::MlDsaKeyEncoding => "ML-DSA key encoding",
            Self::MlDsaSignatureEncoding => "ML-DSA signature encoding",
            Self::MlDsaRejected => "ML-DSA rejected",
            Self::Ed25519Rejected => "Ed25519 rejected",
            Self::MlDsaSign => "ML-DSA signing",
            Self::SlhRejected => "SLH-DSA rejected",
            Self::SlhSign => "SLH-DSA signing",
            Self::Phrase(reason) => reason,
            Self::Kdf => "key derivation",
        }
    }
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Length {
                what,
                expected,
                actual,
            } => {
                write!(f, "{what}: expected {expected} bytes, got {actual}")
            }
            other => f.write_str(other.kind()),
        }
    }
}

impl std::error::Error for Error {}
