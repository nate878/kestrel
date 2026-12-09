//! Signature contexts (spec C1, C2): `"KESTREL" ‖ layout ‖ protocol_ver ‖ role_len ‖ role ‖ chain_id`.
//!
//! Contexts are built only from the role enums below, so no caller can pass free-form bytes. A
//! composite key takes only a [`CompositeContext`] and an SLH-DSA key only an [`SlhContext`].

/// Protocol version bound into every context: `0x0001` on the testnet.
pub const PROTOCOL_VERSION: u16 = 0x0001;

const MAGIC: &[u8; 7] = b"KESTREL";

/// A suite from the registry (spec C3). Reserved and unassigned values have no variant.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Suite {
    /// `0x0001`: RFC 10073 MLDSA44-Ed25519-SHA512.
    Composite,
    /// `0x0101`: SLH-DSA-SHA2-128s.
    SlhDsa,
}

impl Suite {
    pub fn id(self) -> u16 {
        match self {
            Self::Composite => 0x0001,
            Self::SlhDsa => 0x0101,
        }
    }

    /// Rejects the reserved `0x0002` and every unassigned value.
    pub fn from_id(id: u16) -> Result<Self, crate::Error> {
        match id {
            0x0001 => Ok(Self::Composite),
            0x0101 => Ok(Self::SlhDsa),
            other => Err(crate::Error::Suite(other)),
        }
    }
}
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
    pub const ALL: [Self; 4] = [Self::Tx, Self::Vote, Self::Handshake, Self::PaymentRequest];

    pub(crate) fn name(self) -> &'static str {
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
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::AuthorityRotate => "authority-rotate",
            Self::Checkpoint => "checkpoint",
        }
    }
}

/// The context for a composite signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct CompositeContext {
    role: CompositeRole,
    bytes: Vec<u8>,
}

impl CompositeContext {
    pub fn new(role: CompositeRole, chain_id: &ChainId) -> Self {
        let bytes = build(PROTOCOL_VERSION, role.name(), &chain_id.0);
        Self { role, bytes }
    }

    pub fn role(&self) -> CompositeRole {
        self.role
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
    }

    #[cfg(test)]
    pub(crate) fn with_version(role: CompositeRole, chain_id: &ChainId, version: u16) -> Self {
        let bytes = build(version, role.name(), &chain_id.0);
        Self { role, bytes }
    }
}

/// The context for an SLH-DSA signature.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlhContext {
    role: &'static str,
    bytes: Vec<u8>,
}

/// The `trust-update` role name; it has no [`SlhRole`] variant because its chain ID is fixed.
pub(crate) const TRUST_UPDATE: &str = "trust-update";

impl SlhContext {
    pub fn new(role: SlhRole, chain_id: &ChainId) -> Self {
        Self::build_with(PROTOCOL_VERSION, role.name(), &chain_id.0)
    }

    /// `trust-update` applies to the whole network, so its chain ID is 32 zero bytes.
    pub fn trust_update() -> Self {
        Self::build_with(PROTOCOL_VERSION, TRUST_UPDATE, &[0; 32])
    }

    #[cfg(test)]
    pub(crate) fn with_version(role: SlhRole, chain_id: &ChainId, version: u16) -> Self {
        Self::build_with(version, role.name(), &chain_id.0)
    }

    #[cfg(test)]
    pub(crate) fn trust_update_with_version(version: u16) -> Self {
        Self::build_with(version, TRUST_UPDATE, &[0; 32])
    }

    fn build_with(version: u16, role: &'static str, chain_id: &[u8; 32]) -> Self {
        let bytes = build(version, role, chain_id);
        Self { role, bytes }
    }

    /// The role name, from the spec's role table.
    pub fn role(&self) -> &'static str {
        self.role
    }

    pub fn as_bytes(&self) -> &[u8] {
        &self.bytes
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

    /// Spec C3: only registry suites decode, and reserved roles cannot be built.
    #[test]
    fn reserved_suite_and_role_rejected() {
        assert_eq!(Suite::from_id(0x0001), Ok(Suite::Composite));
        assert_eq!(Suite::from_id(0x0101), Ok(Suite::SlhDsa));
        for id in [0x0000, 0x0002, 0x0003, 0x0100, 0x0102, 0xffff] {
            assert_eq!(
                Suite::from_id(id),
                Err(crate::Error::Suite(id)),
                "{id:#06x}"
            );
        }
        for s in [Suite::Composite, Suite::SlhDsa] {
            assert_eq!(Suite::from_id(s.id()), Ok(s));
        }
        let reserved = ["release-genesis", "release-binary", "recovery"];
        for role in CompositeRole::ALL {
            assert!(!reserved.contains(&role.name()), "{role:?}");
        }
        for role in [SlhRole::AuthorityRotate, SlhRole::Checkpoint] {
            assert!(!reserved.contains(&role.name()), "{role:?}");
        }
        assert!(!reserved.contains(&SlhContext::trust_update().role()));
    }

    #[test]
    fn version_is_bound() {
        let c = chain(1);
        let v2 = build(2, "tx", &c.0);
        assert_ne!(v2, CompositeContext::new(CompositeRole::Tx, &c).as_bytes());
        assert_eq!(&v2[8..10], &[0x00, 0x02]);
    }
}
