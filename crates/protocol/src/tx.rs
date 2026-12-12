//! The transaction (protocol spec, Transaction; P1–P3).
//!
//! The decoder reads the fixed layout field by field from the input and allocates nothing: an
//! input over `TX_MAX` is refused on its length first (P2), and every field has a fixed size.
//! Only `tx_type` transfer decodes in M1. Signature, keys and chain checks are execution's (V).

use crate::reader::{Reader, Short};
use commonware_cryptography::sha256::Digest;
use kestrel_crypto::{
    address::Address,
    composite::{PUBLIC_KEY_LEN, SIGNATURE_LEN},
    context::{ChainId, CompositeContext, CompositeRole, Suite},
    id::message_id,
};

pub const TX_VERSION: u8 = 0x01;
/// The largest transaction in M1, in bytes.
pub const TX_MAX: usize = 8_192;
/// The smallest transaction: a transfer without keys.
pub const TX_MIN: usize = 2_662;
/// First-send keys: `suite u16 ‖ composite public key ‖ recovery fingerprint [32]`.
pub const KEYS_BYTES: usize = 2 + PUBLIC_KEY_LEN + 32;
/// The transfer's `tx_type`, the only one M1 accepts.
pub const TRANSFER: u16 = 0x0001;
/// A transfer's payload: `recipient [32] ‖ amount u64 ‖ reference u64`.
pub const TRANSFER_PAYLOAD: u32 = 48;

/// Version, chain ID, type, sender, nonce, recent, fee cap, tip and keys flag.
const PREFIX: usize = 1 + 32 + 2 + 32 + 8 + 32 + 8 + 8 + 1;
const _: () = assert!(PREFIX + 4 + TRANSFER_PAYLOAD as usize + 2 + SIGNATURE_LEN == TX_MIN);

/// First-send keys (V4): the composite spending key and the recovery key's fingerprint.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Keys {
    pub public_key: [u8; PUBLIC_KEY_LEN],
    pub recovery: [u8; 32],
}

impl Keys {
    /// Reads `suite ‖ public key ‖ recovery fingerprint`, giving back the suite for the caller
    /// to refuse unless it is `0x0001`.
    pub(crate) fn read(r: &mut Reader<'_>) -> Result<(u16, Self), Short> {
        let suite = r.u16()?;
        let public_key = r.array()?;
        let recovery = r.array()?;
        Ok((
            suite,
            Self {
                public_key,
                recovery,
            },
        ))
    }

    pub(crate) fn write(&self, out: &mut Vec<u8>) {
        out.extend_from_slice(&Suite::Composite.id().to_be_bytes());
        out.extend_from_slice(&self.public_key);
        out.extend_from_slice(&self.recovery);
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transfer {
    pub recipient: Address,
    pub amount: u64,
    pub reference: u64,
}

/// A decoded transfer. Its fields give back exactly the bytes it was decoded from.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Transaction {
    pub chain_id: ChainId,
    pub sender: Address,
    pub nonce: u64,
    /// The block digest of a recent block (execution V2).
    pub recent: Digest,
    pub max_fee_per_byte: u64,
    pub tip: u64,
    pub keys: Option<Keys>,
    pub transfer: Transfer,
    /// Composite, role `tx`, over [`Transaction::message`].
    pub signature: [u8; SIGNATURE_LEN],
}

/// Why bytes are not a transaction (P1, P2).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TxError {
    /// Over `TX_MAX` bytes.
    TooLong(usize),
    /// The field at offset `at` runs past the end of the `len`-byte input.
    Truncated {
        at: usize,
        len: usize,
    },
    Version(u8),
    /// Not a transfer: the tip receipt's `0x0000`, or a type M1 does not accept.
    Type(u16),
    KeysFlag(u8),
    KeySuite(u16),
    /// A `payload_len` other than the transfer's 48.
    PayloadLen(u32),
    AuthSuite(u16),
    /// Bytes after the signature.
    Trailing(usize),
}

impl From<Short> for TxError {
    fn from(s: Short) -> Self {
        Self::Truncated {
            at: s.at,
            len: s.len,
        }
    }
}

impl Transaction {
    pub fn decode(bytes: &[u8]) -> Result<Self, TxError> {
        if bytes.len() > TX_MAX {
            return Err(TxError::TooLong(bytes.len()));
        }
        let mut r = Reader::new(bytes);
        let version = r.u8()?;
        if version != TX_VERSION {
            return Err(TxError::Version(version));
        }
        let chain_id = ChainId(r.array()?);
        let tx_type = r.u16()?;
        if tx_type != TRANSFER {
            return Err(TxError::Type(tx_type));
        }
        let sender = Address::from_hash(r.array()?);
        let nonce = r.u64()?;
        let recent = Digest::from(r.array::<32>()?);
        let max_fee_per_byte = r.u64()?;
        let tip = r.u64()?;
        let keys = match r.u8()? {
            0 => None,
            1 => {
                let (suite, keys) = Keys::read(&mut r)?;
                if suite != Suite::Composite.id() {
                    return Err(TxError::KeySuite(suite));
                }
                Some(keys)
            }
            flag => return Err(TxError::KeysFlag(flag)),
        };
        let payload_len = r.u32()?;
        if payload_len != TRANSFER_PAYLOAD {
            return Err(TxError::PayloadLen(payload_len));
        }
        let recipient = Address::from_hash(r.array()?);
        let amount = r.u64()?;
        let reference = r.u64()?;
        let auth_suite = r.u16()?;
        if auth_suite != Suite::Composite.id() {
            return Err(TxError::AuthSuite(auth_suite));
        }
        let signature = r.array()?;
        if r.remaining() != 0 {
            return Err(TxError::Trailing(r.remaining()));
        }
        Ok(Self {
            chain_id,
            sender,
            nonce,
            recent,
            max_fee_per_byte,
            tip,
            keys,
            transfer: Transfer {
                recipient,
                amount,
                reference,
            },
            signature,
        })
    }

    /// 2,662 bytes, or 4,040 with first-send keys.
    pub fn encoded_len(&self) -> usize {
        TX_MIN + self.keys.as_ref().map_or(0, |_| KEYS_BYTES)
    }

    /// M, the signed message: every byte before `signature`.
    pub fn message(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.encoded_len());
        out.push(TX_VERSION);
        out.extend_from_slice(&self.chain_id.0);
        out.extend_from_slice(&TRANSFER.to_be_bytes());
        out.extend_from_slice(self.sender.hash());
        out.extend_from_slice(&self.nonce.to_be_bytes());
        out.extend_from_slice(&self.recent.0);
        out.extend_from_slice(&self.max_fee_per_byte.to_be_bytes());
        out.extend_from_slice(&self.tip.to_be_bytes());
        match &self.keys {
            None => out.push(0),
            Some(keys) => {
                out.push(1);
                keys.write(&mut out);
            }
        }
        out.extend_from_slice(&TRANSFER_PAYLOAD.to_be_bytes());
        out.extend_from_slice(self.transfer.recipient.hash());
        out.extend_from_slice(&self.transfer.amount.to_be_bytes());
        out.extend_from_slice(&self.transfer.reference.to_be_bytes());
        out.extend_from_slice(&Suite::Composite.id().to_be_bytes());
        out
    }

    /// The exact bytes: M, then the signature.
    pub fn encode(&self) -> Vec<u8> {
        let mut out = self.message();
        out.extend_from_slice(&self.signature);
        out
    }

    /// The transaction ID: I1 over M with role `tx` (P3). The signature is never an input.
    pub fn id(&self) -> [u8; 32] {
        message_id(
            &CompositeContext::new(CompositeRole::Tx, &self.chain_id),
            &self.message(),
        )
    }
}
