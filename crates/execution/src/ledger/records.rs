//! Account records (execution spec, State and formats; A1): the balance leaf under the account
//! hash, and the key record under `H("KESTREL-KEYS", account hash)`. Both are read exactly, and
//! any disagreement between them is corruption.

use crate::state::{Key, Value};
use commonware_cryptography::{Hasher as _, Sha256};
use kestrel_crypto::{address::Address, composite::CompositePublicKey, context::Suite};

pub const RECORD_VERSION: u8 = 0x01;
pub const LEAF_BYTES: usize = 32;
pub const KEY_RECORD_BYTES: usize = 1_379;
const PUBLIC_KEY_BYTES: usize = 1_344;
const KEYS_TAG: &[u8] = b"KESTREL-KEYS";
/// `flags` bit 0: the key record is stored.
const HAS_KEYS: u8 = 0x01;

/// `version ‖ flags ‖ 6 zero bytes ‖ balance u64 ‖ nonce u64 ‖ 8 zero bytes`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct BalanceLeaf {
    pub balance: u64,
    pub nonce: u64,
    pub has_keys: bool,
}

/// `version ‖ suite u16 = 0x0001 ‖ composite public key [1,344] ‖ recovery fingerprint [32]`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct KeyRecord {
    pub public_key: [u8; PUBLIC_KEY_BYTES],
    pub recovery: [u8; 32],
}

/// An account as stored: its leaf, and its key record exactly when the leaf says so.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Account {
    pub leaf: BalanceLeaf,
    pub keys: Option<KeyRecord>,
}

/// Why stored records are corrupt (A1). The caller stops the node.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum RecordError {
    LeafLength(usize),
    LeafVersion(u8),
    /// A flag bit other than bit 0, or a reserved byte, is set.
    LeafReserved,
    KeyRecordLength(usize),
    KeyRecordVersion(u8),
    KeyRecordSuite(u16),
    /// The stored composite public key does not decode.
    KeyInvalid,
    /// The stored keys do not hash to the account (crypto A1).
    KeysNotAccount,
    /// The leaf's flag says keys are stored, and none are.
    FlagWithoutKeys,
    /// A key record is stored, and the leaf's flag does not say so.
    KeysWithoutFlag,
    /// A key record is stored for an account with no balance leaf.
    KeysWithoutLeaf,
}

/// The state key of an account's balance leaf: its account hash.
pub fn leaf_key(account: &Address) -> Key {
    Key::new(*account.hash())
}

/// The state key of an account's key record: `H("KESTREL-KEYS", account hash)`.
pub fn key_record_key(account: &Address) -> Key {
    Key::new(Sha256::hash(&[KEYS_TAG, account.hash()]).0)
}

impl BalanceLeaf {
    pub fn encode(&self) -> Value {
        let mut out = vec![0u8; LEAF_BYTES];
        out[0] = RECORD_VERSION;
        out[1] = if self.has_keys { HAS_KEYS } else { 0 };
        out[8..16].copy_from_slice(&self.balance.to_be_bytes());
        out[16..24].copy_from_slice(&self.nonce.to_be_bytes());
        out
    }

    pub fn decode(bytes: &[u8]) -> Result<Self, RecordError> {
        let bytes: &[u8; LEAF_BYTES] = bytes
            .try_into()
            .map_err(|_| RecordError::LeafLength(bytes.len()))?;
        if bytes[0] != RECORD_VERSION {
            return Err(RecordError::LeafVersion(bytes[0]));
        }
        let flags = bytes[1];
        if flags & !HAS_KEYS != 0
            || bytes[2..8].iter().any(|&b| b != 0)
            || bytes[24..].iter().any(|&b| b != 0)
        {
            return Err(RecordError::LeafReserved);
        }
        let word = |at: usize| {
            let mut w = [0u8; 8];
            w.copy_from_slice(&bytes[at..at + 8]);
            u64::from_be_bytes(w)
        };
        Ok(Self {
            balance: word(8),
            nonce: word(16),
            has_keys: flags & HAS_KEYS != 0,
        })
    }
}

impl KeyRecord {
    pub fn encode(&self) -> Value {
        let mut out = Vec::with_capacity(KEY_RECORD_BYTES);
        out.push(RECORD_VERSION);
        out.extend_from_slice(&Suite::Composite.id().to_be_bytes());
        out.extend_from_slice(&self.public_key);
        out.extend_from_slice(&self.recovery);
        out
    }

    /// Reads a key record and checks that its keys are `account`'s own (A1).
    pub fn decode(bytes: &[u8], account: &Address) -> Result<Self, RecordError> {
        if bytes.len() != KEY_RECORD_BYTES {
            return Err(RecordError::KeyRecordLength(bytes.len()));
        }
        if bytes[0] != RECORD_VERSION {
            return Err(RecordError::KeyRecordVersion(bytes[0]));
        }
        let suite = u16::from_be_bytes([bytes[1], bytes[2]]);
        if suite != Suite::Composite.id() {
            return Err(RecordError::KeyRecordSuite(suite));
        }
        let mut record = Self {
            public_key: [0; PUBLIC_KEY_BYTES],
            recovery: [0; 32],
        };
        record
            .public_key
            .copy_from_slice(&bytes[3..3 + PUBLIC_KEY_BYTES]);
        record
            .recovery
            .copy_from_slice(&bytes[3 + PUBLIC_KEY_BYTES..]);
        let key = CompositePublicKey::from_bytes(&record.public_key)
            .map_err(|_| RecordError::KeyInvalid)?;
        if Address::wallet_account_from_fingerprint(&key, &record.recovery) != *account {
            return Err(RecordError::KeysNotAccount);
        }
        Ok(record)
    }
}

/// Reads `account`'s stored records, given the values under [`leaf_key`] and
/// [`key_record_key`]: `None` if it has neither.
pub fn account(
    account: &Address,
    leaf: Option<&[u8]>,
    keys: Option<&[u8]>,
) -> Result<Option<Account>, RecordError> {
    let Some(leaf) = leaf else {
        return match keys {
            Some(_) => Err(RecordError::KeysWithoutLeaf),
            None => Ok(None),
        };
    };
    let leaf = BalanceLeaf::decode(leaf)?;
    let keys = match (leaf.has_keys, keys) {
        (true, Some(bytes)) => Some(KeyRecord::decode(bytes, account)?),
        (true, None) => return Err(RecordError::FlagWithoutKeys),
        (false, Some(_)) => return Err(RecordError::KeysWithoutFlag),
        (false, None) => None,
    };
    Ok(Some(Account { leaf, keys }))
}
