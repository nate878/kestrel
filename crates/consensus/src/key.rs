//! `ValidatorKey` and `VoteSignature`: the composite key and signature as Commonware types
//! (spec "Keys and signatures", V7, V8).

use core::fmt;
use core::hash::{Hash, Hasher};
use core::ops::Deref;
use std::sync::Arc;

use bytes::BufMut;
use commonware_codec::{Buf, Error as CodecError, FixedSize, Read, ReadExt, Write};
use commonware_utils::{Array, Span};
use kestrel_crypto::composite::{CompositePublicKey, PUBLIC_KEY_LEN, SIGNATURE_LEN};

/// A validator's composite public key: its participant identity and its vote key. It decodes
/// canonically (crypto spec N1, N3) and orders by its bytes, so a committee's ascending record
/// order is Commonware's `Set` order.
#[derive(Clone)]
pub struct ValidatorKey(Arc<CompositePublicKey>);

impl ValidatorKey {
    /// Decodes a composite public key; non-canonical keys are rejected.
    pub fn from_bytes(bytes: &[u8]) -> Result<Self, kestrel_crypto::Error> {
        CompositePublicKey::from_bytes(bytes).map(|k| Self(Arc::new(k)))
    }

    pub fn composite(&self) -> &CompositePublicKey {
        &self.0
    }
}

impl From<CompositePublicKey> for ValidatorKey {
    fn from(key: CompositePublicKey) -> Self {
        Self(Arc::new(key))
    }
}

impl PartialEq for ValidatorKey {
    fn eq(&self, other: &Self) -> bool {
        self.0.as_bytes() == other.0.as_bytes()
    }
}

impl Eq for ValidatorKey {}

impl Ord for ValidatorKey {
    fn cmp(&self, other: &Self) -> core::cmp::Ordering {
        self.0.as_bytes().cmp(other.0.as_bytes())
    }
}

impl PartialOrd for ValidatorKey {
    fn partial_cmp(&self, other: &Self) -> Option<core::cmp::Ordering> {
        Some(self.cmp(other))
    }
}

impl Hash for ValidatorKey {
    fn hash<H: Hasher>(&self, state: &mut H) {
        self.0.as_bytes().hash(state);
    }
}

impl fmt::Debug for ValidatorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "ValidatorKey({self})")
    }
}

/// The Ed25519 half in hex: short, and unique among canonical keys of one committee in practice.
impl fmt::Display for ValidatorKey {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        short_hex(f, &self.0.as_bytes()[PUBLIC_KEY_LEN - 32..])
    }
}

impl AsRef<[u8]> for ValidatorKey {
    fn as_ref(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl Deref for ValidatorKey {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        self.0.as_bytes()
    }
}

impl FixedSize for ValidatorKey {
    const SIZE: usize = PUBLIC_KEY_LEN;
}

impl Write for ValidatorKey {
    fn write(&self, buf: &mut impl BufMut) {
        buf.put_slice(self.0.as_bytes());
    }
}

impl Read for ValidatorKey {
    type Cfg = ();

    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, CodecError> {
        let bytes = <[u8; PUBLIC_KEY_LEN]>::read(buf)?;
        Self::from_bytes(&bytes).map_err(|e| CodecError::Invalid("ValidatorKey", e.kind()))
    }
}

impl Span for ValidatorKey {}
impl Array for ValidatorKey {}

/// Spec V8: the identity CW's p2p authenticates, under handshake spec I1. Votes are checked by
/// the scheme (V4), never here (I4).
impl commonware_cryptography::Verifier for ValidatorKey {
    type Signature = VoteSignature;

    fn verify(&self, namespace: &[u8], msg: &[u8], sig: &VoteSignature) -> bool {
        crate::handshake::verify(self, namespace, msg, sig)
    }
}

impl commonware_cryptography::PublicKey for ValidatorKey {}

/// A composite signature, as carried on the wire (2,484 bytes). Decoding only takes the bytes;
/// the canonical checks run when it is verified (V4).
#[derive(Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct VoteSignature(pub [u8; SIGNATURE_LEN]);

impl fmt::Debug for VoteSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "VoteSignature({self})")
    }
}

impl fmt::Display for VoteSignature {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        short_hex(f, &self.0[SIGNATURE_LEN - 64..])
    }
}

impl AsRef<[u8]> for VoteSignature {
    fn as_ref(&self) -> &[u8] {
        &self.0
    }
}

impl Deref for VoteSignature {
    type Target = [u8];
    fn deref(&self) -> &[u8] {
        &self.0
    }
}

impl FixedSize for VoteSignature {
    const SIZE: usize = SIGNATURE_LEN;
}

impl Write for VoteSignature {
    fn write(&self, buf: &mut impl BufMut) {
        buf.put_slice(&self.0);
    }
}

impl Read for VoteSignature {
    type Cfg = ();

    fn read_cfg(buf: &mut impl Buf, _: &()) -> Result<Self, CodecError> {
        <[u8; SIGNATURE_LEN]>::read(buf).map(Self)
    }
}

impl Span for VoteSignature {}
impl Array for VoteSignature {}
impl commonware_cryptography::Signature for VoteSignature {}

/// The first 8 bytes in hex, for logs.
fn short_hex(f: &mut fmt::Formatter<'_>, bytes: &[u8]) -> fmt::Result {
    bytes.iter().take(8).try_for_each(|b| write!(f, "{b:02x}"))
}
