//! Signature contexts (spec C1, C2): `"KESTREL" ‖ layout ‖ protocol_ver ‖ role_len ‖ role ‖ chain_id`.
//!
//! Contexts are built only from the role enums below, so no caller can pass free-form bytes. A
//! composite key takes only a [`CompositeContext`] and an SLH-DSA key only an [`SlhContext`].

/// Protocol version bound into every context: `0x0001` on the testnet.
pub const PROTOCOL_VERSION: u16 = 0x0001;

const MAGIC: &[u8; 7] = b"KESTREL";
const LAYOUT: u8 = 0x01;

/// A chain ID: `SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)` (protocol spec).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub struct ChainId(pub [u8; 32]);

/// Roles signed by composite (suite `0x0001`) keys.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CompositeRole {
    Tx,
    Vote,
    Handshake,
    PaymentRequest,
}

impl CompositeRole {
    fn name(self) -> &'static str {
        match self {
            Self::Tx => "tx",
            Self::Vote => "vote",
            Self::Handshake => "handshake",
            Self::PaymentRequest => "payment-request",
        }
    }
}

/// Chain-bound roles signed by SLH-DSA (suite `0x0101`) keys. `trust-update` is network-wide and
/// has its own constructor, [`SlhContext::trust_update`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SlhRole {
    AuthorityRotate,
    Checkpoint,
}

impl SlhRole {
    fn name(self) -> &'static str {
        match self {
            Self::AuthorityRotate => "authority-rotate",
            Self::Checkpoint => "checkpoint",
        }
    }
}

/// The context for a composite signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompositeContext(Vec<u8>);

impl CompositeContext {
    pub fn new(role: CompositeRole, chain_id: &ChainId) -> Self {
        Self(build(PROTOCOL_VERSION, role.name(), &chain_id.0))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }

    #[cfg(test)]
    pub(crate) fn with_version(role: CompositeRole, chain_id: &ChainId, version: u16) -> Self {
        Self(build(version, role.name(), &chain_id.0))
    }
}

/// The context for an SLH-DSA signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlhContext(Vec<u8>);

impl SlhContext {
    pub fn new(role: SlhRole, chain_id: &ChainId) -> Self {
        Self(build(PROTOCOL_VERSION, role.name(), &chain_id.0))
    }

    /// `trust-update` applies to the whole network, so its chain ID is 32 zero bytes.
    pub fn trust_update() -> Self {
        Self(build(PROTOCOL_VERSION, "trust-update", &[0; 32]))
    }

    #[cfg(test)]
    pub(crate) fn with_version(role: SlhRole, chain_id: &ChainId, version: u16) -> Self {
        Self(build(version, role.name(), &chain_id.0))
    }

    #[cfg(test)]
    pub(crate) fn trust_update_with_version(version: u16) -> Self {
        Self(build(version, "trust-update", &[0; 32]))
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.0
    }
}

/// Role names are fixed ASCII strings of at most 16 bytes, so every context is at most 59 bytes.
fn build(version: u16, role: &'static str, chain_id: &[u8; 32]) -> Vec<u8> {
    let mut v = Vec::with_capacity(MAGIC.len() + 4 + role.len() + 32);
    v.extend_from_slice(MAGIC);
    v.push(LAYOUT);
    v.extend_from_slice(&version.to_be_bytes());
    v.push(role.len() as u8);
    v.extend_from_slice(role.as_bytes());
    v.extend_from_slice(chain_id);
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    fn chain(b: u8) -> ChainId {
        ChainId([b; 32])
    }

    fn expected(role: &str, chain: [u8; 32]) -> Vec<u8> {
        let mut v = b"KESTREL".to_vec();
        v.push(0x01);
        v.extend_from_slice(&[0x00, 0x01]);
        v.push(role.len() as u8);
        v.extend_from_slice(role.as_bytes());
        v.extend_from_slice(&chain);
        v
    }

    #[test]
    fn layout_matches_spec() {
        let c = chain(7);
        let composite = [
            (CompositeRole::Tx, "tx", 45),
            (CompositeRole::Vote, "vote", 47),
            (CompositeRole::Handshake, "handshake", 52),
            (CompositeRole::PaymentRequest, "payment-request", 58),
        ];
        for (role, name, len) in composite {
            let ctx = CompositeContext::new(role, &c);
            assert_eq!(ctx.as_bytes(), expected(name, c.0).as_slice(), "{name}");
            assert_eq!(ctx.as_bytes().len(), len, "{name}");
        }
        let slh = [
            (SlhRole::AuthorityRotate, "authority-rotate", 59),
            (SlhRole::Checkpoint, "checkpoint", 53),
        ];
        for (role, name, len) in slh {
            let ctx = SlhContext::new(role, &c);
            assert_eq!(ctx.as_bytes(), expected(name, c.0).as_slice(), "{name}");
            assert_eq!(ctx.as_bytes().len(), len, "{name}");
        }
        let tu = SlhContext::trust_update();
        assert_eq!(tu.as_bytes(), expected("trust-update", [0; 32]).as_slice());
        assert_eq!(tu.as_bytes().len(), 55);
    }

    #[test]
    fn version_is_bound() {
        let c = chain(1);
        let v2 = build(2, "tx", &c.0);
        assert_ne!(v2, CompositeContext::new(CompositeRole::Tx, &c).as_bytes());
        assert_eq!(&v2[8..10], &[0x00, 0x02]);
    }
}
