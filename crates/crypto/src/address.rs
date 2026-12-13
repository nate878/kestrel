//! Key fingerprints and account addresses (spec "Key fingerprint and address", A1–A3).

use bech32::primitives::decode::UncheckedHrpstring;
use bech32::{Bech32m, ByteIterExt, Fe32, Fe32IterExt, Hrp};
use sha2::{Digest, Sha256};

use crate::Error;
use crate::composite::CompositePublicKey;
use crate::context::Suite;
use crate::slh::SlhPublicKey;

/// Every address is this many characters: `k1`, the type, 52 of hash and 6 of checksum.
pub const ADDRESS_LEN: usize = 61;

const HRP: Hrp = Hrp::parse_unchecked("k");

/// The wallet-account type, 5-bit value 0 (`q`). The contract type (1, `p`) is reserved.
const WALLET_ACCOUNT: Fe32 = Fe32::Q;

/// `SHA-256("KESTREL-FPR" ‖ suite ‖ public key)` of an SLH-DSA key.
pub fn fingerprint(pk: &SlhPublicKey) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(b"KESTREL-FPR");
    h.update(Suite::SlhDsa.id().to_be_bytes());
    h.update(pk.as_bytes());
    h.finalize().into()
}

/// An account address: its 32-byte address hash. Only the wallet-account type exists.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Address([u8; 32]);

impl Address {
    /// The address of a wallet account (A1): its composite spending key and the fingerprint of
    /// its SLH-DSA recovery key.
    pub fn wallet_account(spending: &CompositePublicKey, recovery: &SlhPublicKey) -> Self {
        Self::wallet_account_from_fingerprint(spending, &fingerprint(recovery))
    }

    /// The same address from the recovery key's fingerprint, as a genesis account or first-send
    /// keys carry it (protocol spec).
    pub fn wallet_account_from_fingerprint(
        spending: &CompositePublicKey,
        recovery_fingerprint: &[u8; 32],
    ) -> Self {
        let mut h = Sha256::new();
        h.update(b"KESTREL-ADDR");
        h.update([WALLET_ACCOUNT.to_u8()]);
        h.update(Suite::Composite.id().to_be_bytes());
        h.update(spending.as_bytes());
        h.update(recovery_fingerprint);
        Self(h.finalize().into())
    }

    pub fn from_hash(hash: [u8; 32]) -> Self {
        Self(hash)
    }

    pub fn hash(&self) -> &[u8; 32] {
        &self.0
    }

    /// `k1`, the type character, then Bech32m of the hash (A1).
    pub fn encode(&self) -> String {
        self.0
            .iter()
            .copied()
            .bytes_to_fes()
            .with_checksum::<Bech32m>(&HRP)
            .with_witness_version(WALLET_ACCOUNT)
            .chars()
            .collect()
    }

    /// Accepts only the exact encoding `encode` gives (A2); any other string is rejected, naming
    /// the check that failed.
    pub fn decode(s: &str) -> Result<Self, Error> {
        if s.len() != ADDRESS_LEN {
            return Err(Error::Address("address length"));
        }
        if s.bytes().any(|b| b.is_ascii_uppercase()) {
            return Err(Error::Address("address case"));
        }
        let parsed = UncheckedHrpstring::new(s).map_err(|_| Error::Address("address encoding"))?;
        if parsed.hrp() != HRP {
            return Err(Error::Address("address HRP"));
        }
        let checked = parsed
            .validate_and_remove_checksum::<Bech32m>()
            .map_err(|_| Error::Address("address checksum"))?;
        let mut fes = checked.fe32_iter();
        if fes.next() != Some(WALLET_ACCOUNT) {
            return Err(Error::Address("address type"));
        }
        let fes: Vec<Fe32> = fes.collect();
        // 52 groups carry 260 bits: the 256-bit hash, then 4 padding bits that must be zero.
        if fes.len() != 52 {
            return Err(Error::Address("address length"));
        }
        if fes.last().is_some_and(|f| f.to_u8() & 0x0f != 0) {
            return Err(Error::Address("address padding"));
        }
        let bytes: Vec<u8> = fes.into_iter().fes_to_bytes().collect();
        let hash = <[u8; 32]>::try_from(bytes).map_err(|_| Error::Address("address length"))?;
        let address = Self(hash);
        if address.encode() != s {
            return Err(Error::Address("address not canonical"));
        }
        Ok(address)
    }
}

#[cfg(test)]
#[path = "address_tests.rs"]
mod tests;
