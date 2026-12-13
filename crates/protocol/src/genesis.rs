//! The genesis body (protocol spec, Genesis; P5's body items; P2's `account_count`).
//!
//! The decoder checks the body's layout and P5's body items: version 1, L = 2⁶³, a committee
//! record of epoch 0 with `activation_height` 1 and 4 to 127 members, one payout per member, at
//! most 512 accounts in strictly ascending address order whose balances sum within a u64, and
//! keys, where given, that hash to their account (crypto A1). The record's members are
//! consensus's to check (W1), and the genesis header and block are M1 PR 2's.

use crate::{
    reader::{Reader, Short},
    tx::Keys,
};
use commonware_cryptography::{Hasher as _, Sha256, sha256::Digest};
use kestrel_crypto::{
    address::Address,
    composite::CompositePublicKey,
    context::{ChainId, Suite},
};

pub const GENESIS_VERSION: u8 = 0x01;
/// L in M1 and M2: one epoch.
pub const EPOCH_LENGTH_M1: u64 = 1 << 63;
pub const ACCOUNTS_MAX: usize = 512;
/// Committee sizes a genesis allows (consensus W1).
pub const COMMITTEE_MIN: usize = 4;
pub const COMMITTEE_MAX: usize = 127;
const RECORD_VERSION: u8 = 0x01;
/// The record's `version ‖ epoch ‖ activation_height ‖ count`, then its members.
const RECORD_HEAD: usize = 19;
const MEMBER_BYTES: usize = 1_354;
const CHAIN_ID_TAG: &[u8] = b"KESTREL-CHAIN-ID";
const COMMITTEE_TAG: &[u8] = b"KESTREL-COMMITTEE";
const KEY_BYTES: usize = 1_344;

/// One committee record member: `suite u16 ‖ public key [1,344] ‖ weight u64` (wallet-trust).
/// Its checks are consensus's (W1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RecordMember {
    pub suite: u16,
    pub public_key: [u8; KEY_BYTES],
    pub weight: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct GenesisAccount {
    pub address: Address,
    pub balance: u64,
    pub keys: Option<Keys>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Genesis {
    pub time_ms: u64,
    pub epoch_length: u64,
    pub fee_per_byte: u64,
    pub sig_fee: u64,
    pub creation_fee: u64,
    /// Epoch 0's committee record (wallet-trust), its exact bytes.
    pub committee_record: Vec<u8>,
    /// One per member, in committee order.
    pub payouts: Vec<Address>,
    pub accounts: Vec<GenesisAccount>,
}

/// Why bytes are not a genesis body (P5, P2). `index` is an account's position.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum GenesisError {
    /// The field at offset `at` runs past the end of the `len`-byte input.
    Truncated {
        at: usize,
        len: usize,
    },
    Version(u8),
    /// An L other than 2⁶³.
    EpochLength(u64),
    RecordVersion(u8),
    /// A committee record for an epoch other than 0.
    RecordEpoch(u64),
    /// An `activation_height` other than 1.
    ActivationHeight(u64),
    /// A member count outside 4 ..= 127.
    CommitteeSize(usize),
    /// An `account_count` over 512.
    AccountCount(usize),
    /// An address not above the previous account's.
    AccountOrder {
        index: usize,
    },
    /// The balances so far sum past `u64::MAX`.
    BalanceOverflow {
        index: usize,
    },
    KeysFlag {
        index: usize,
        flag: u8,
    },
    KeySuite {
        index: usize,
        suite: u16,
    },
    /// The composite public key does not decode (crypto spec).
    KeyInvalid {
        index: usize,
    },
    /// The keys do not hash to the account (crypto A1).
    KeysNotAccount {
        index: usize,
    },
    Trailing(usize),
}

impl From<Short> for GenesisError {
    fn from(s: Short) -> Self {
        Self::Truncated {
            at: s.at,
            len: s.len,
        }
    }
}

impl Genesis {
    pub fn decode(bytes: &[u8]) -> Result<Self, GenesisError> {
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != GENESIS_VERSION {
            return Err(GenesisError::Version(version));
        }
        let time_ms = r.u64()?;
        let epoch_length = r.u64()?;
        if epoch_length != EPOCH_LENGTH_M1 {
            return Err(GenesisError::EpochLength(epoch_length));
        }
        let fee_per_byte = r.u64()?;
        let sig_fee = r.u64()?;
        let creation_fee = r.u64()?;
        let head = r.take(RECORD_HEAD)?;
        let count = record_count(head)?;
        let members = r.take(count * MEMBER_BYTES)?;
        let payouts = r.take(count * 32)?;
        let account_count = r.u32()? as usize;
        if account_count > ACCOUNTS_MAX {
            return Err(GenesisError::AccountCount(account_count));
        }
        // Nothing is reserved up front: the list grows only as accounts decode (P2).
        let mut accounts: Vec<GenesisAccount> = Vec::new();
        let mut total = 0u64;
        for index in 0..account_count {
            let address = Address::from_hash(r.array()?);
            if accounts
                .last()
                .is_some_and(|prev| address.hash() <= prev.address.hash())
            {
                return Err(GenesisError::AccountOrder { index });
            }
            let balance = r.u64()?;
            total = total
                .checked_add(balance)
                .ok_or(GenesisError::BalanceOverflow { index })?;
            let keys = match r.u8()? {
                0 => None,
                1 => Some(account_keys(&mut r, index, &address)?),
                flag => return Err(GenesisError::KeysFlag { index, flag }),
            };
            accounts.push(GenesisAccount {
                address,
                balance,
                keys,
            });
        }
        if r.remaining() != 0 {
            return Err(GenesisError::Trailing(r.remaining()));
        }
        let mut committee_record = head.to_vec();
        committee_record.extend_from_slice(members);
        Ok(Self {
            time_ms,
            epoch_length,
            fee_per_byte,
            sig_fee,
            creation_fee,
            committee_record,
            payouts: payouts
                .as_chunks::<32>()
                .0
                .iter()
                .map(|hash| Address::from_hash(*hash))
                .collect(),
            accounts,
        })
    }

    /// The body's bytes. Encodes the fields as they are: only [`Genesis::decode`] checks them.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = vec![GENESIS_VERSION];
        for field in [
            self.time_ms,
            self.epoch_length,
            self.fee_per_byte,
            self.sig_fee,
            self.creation_fee,
        ] {
            out.extend_from_slice(&field.to_be_bytes());
        }
        out.extend_from_slice(&self.committee_record);
        for payout in &self.payouts {
            out.extend_from_slice(payout.hash());
        }
        out.extend_from_slice(&(self.accounts.len() as u32).to_be_bytes());
        for account in &self.accounts {
            out.extend_from_slice(account.address.hash());
            out.extend_from_slice(&account.balance.to_be_bytes());
            match &account.keys {
                None => out.push(0),
                Some(keys) => {
                    out.push(1);
                    keys.write(&mut out);
                }
            }
        }
        out
    }
}

impl Genesis {
    /// The committee record's members, in record order. A record [`Genesis::decode`] accepted
    /// always reads; one built by hand whose members do not fill it exactly is refused.
    pub fn members(&self) -> Result<Vec<RecordMember>, GenesisError> {
        let members = self.committee_record.get(RECORD_HEAD..).unwrap_or_default();
        let (chunks, rest) = members.as_chunks::<MEMBER_BYTES>();
        if !rest.is_empty() || self.committee_record.len() < RECORD_HEAD {
            return Err(GenesisError::Trailing(rest.len()));
        }
        chunks
            .iter()
            .map(|chunk| {
                let mut r = Reader::new(chunk);
                Ok(RecordMember {
                    suite: r.u16()?,
                    public_key: r.array()?,
                    weight: r.u64()?,
                })
            })
            .collect()
    }
}

/// `H("KESTREL-COMMITTEE", committee record)`, a header's `next_committee` at genesis
/// (wallet-trust, Header fields).
pub fn committee_hash(record: &[u8]) -> Digest {
    Sha256::hash(&[COMMITTEE_TAG, record])
}

/// The record head's member count, once its version, epoch 0 and `activation_height` 1 hold.
fn record_count(head: &[u8]) -> Result<usize, GenesisError> {
    let mut r = Reader::new(head);
    let version = r.u8()?;
    if version != RECORD_VERSION {
        return Err(GenesisError::RecordVersion(version));
    }
    let epoch = r.u64()?;
    if epoch != 0 {
        return Err(GenesisError::RecordEpoch(epoch));
    }
    let activation = r.u64()?;
    if activation != 1 {
        return Err(GenesisError::ActivationHeight(activation));
    }
    let count = usize::from(r.u16()?);
    if !(COMMITTEE_MIN..=COMMITTEE_MAX).contains(&count) {
        return Err(GenesisError::CommitteeSize(count));
    }
    Ok(count)
}

/// An account's first-send keys: suite `0x0001`, a valid composite key, and the account's own
/// address under crypto A1.
fn account_keys(r: &mut Reader<'_>, index: usize, address: &Address) -> Result<Keys, GenesisError> {
    let suite = r.u16()?;
    if suite != Suite::Composite.id() {
        return Err(GenesisError::KeySuite { index, suite });
    }
    let keys = Keys::read(r)?;
    let spending = CompositePublicKey::from_bytes(&keys.public_key)
        .map_err(|_| GenesisError::KeyInvalid { index })?;
    if Address::wallet_account_from_fingerprint(&spending, &keys.recovery) != *address {
        return Err(GenesisError::KeysNotAccount { index });
    }
    Ok(keys)
}

/// `chain_id = H("KESTREL-CHAIN-ID", genesis body)`.
pub fn chain_id(body: &[u8]) -> ChainId {
    ChainId(Sha256::hash(&[CHAIN_ID_TAG, body]).0)
}
