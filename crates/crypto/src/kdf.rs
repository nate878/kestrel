//! Key derivation (spec K1–K4): BIP-39 phrase → PBKDF2-HMAC-SHA512 seed → HKDF-SHA256 keys.
//!
//! Every key needs the seed; there is no public derivation. Each (purpose, suite) pair has its own
//! function, so no other pair can be asked for. Validator consensus keys are never derived here.

use core::fmt;

use hkdf::Hkdf;
use sha2::{Sha256, Sha512};
use zeroize::Zeroizing;

use crate::Error;
use crate::composite::{CompositePurpose, CompositeSigningKey, PRIVATE_KEY_LEN};
use crate::slh::{KEY_SEED_LEN, SlhPurpose, SlhSigningKey};

const WORDS: usize = 24;
/// 24 words of at most 8 letters need 215 bytes; this leaves room for extra whitespace.
const MAX_PHRASE_BYTES: usize = 512;
const PBKDF2_ROUNDS: u32 = 2048;
const HKDF_SALT: &[u8] = b"KESTREL-KDF";
const INFO_TAG: &[u8; 11] = b"KESTREL-KEY";
const KDF_VERSION: u8 = 0x01;

/// The network a key belongs to. `0x00` is reserved for mainnet and is inactive (spec K3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Network {
    Testnet,
}

impl Network {
    pub fn id(self) -> u8 {
        match self {
            Self::Testnet => 0x01,
        }
    }

    /// Accepts only active networks: mainnet (`0x00`) and unassigned values are rejected.
    pub fn from_id(id: u8) -> Result<Self, Error> {
        match id {
            0x01 => Ok(Self::Testnet),
            other => Err(Error::Network(other)),
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Purpose {
    AccountSpending,
    AccountRecovery,
    ValidatorAuthority,
}

impl Purpose {
    /// (purpose byte, suite).
    fn bytes(self) -> (u8, u16) {
        match self {
            Self::AccountSpending => (0x01, 0x0001),
            Self::AccountRecovery => (0x02, 0x0101),
            Self::ValidatorAuthority => (0x03, 0x0101),
        }
    }
}

/// A canonical 24-word English BIP-39 phrase (K1). Zeroized on drop.
pub struct Phrase(Zeroizing<String>);

impl Phrase {
    /// Accepts exactly 24 wordlist words separated by ASCII whitespace, with a valid checksum.
    /// Input over 512 bytes is rejected before anything is allocated, and the words are counted
    /// before any are copied (K1).
    pub fn parse(text: &str) -> Result<Self, Error> {
        if text.len() > MAX_PHRASE_BYTES {
            return Err(Error::Phrase("too long"));
        }
        if !text.is_ascii() {
            return Err(Error::Phrase("non-ASCII"));
        }
        if text.split_ascii_whitespace().count() != WORDS {
            return Err(Error::Phrase("word count"));
        }
        let mut canonical = Zeroizing::new(String::with_capacity(text.len()));
        for (i, w) in text.split_ascii_whitespace().enumerate() {
            if i > 0 {
                canonical.push(' ');
            }
            canonical.push_str(w);
        }
        bip39::Mnemonic::parse_in_normalized(bip39::Language::English, &canonical).map_err(
            |e| match e {
                bip39::Error::UnknownWord(_) => Error::Phrase("unknown word"),
                bip39::Error::InvalidChecksum => Error::Phrase("checksum"),
                _ => Error::Phrase("word count"),
            },
        )?;
        Ok(Self(canonical))
    }

    /// The phrase for 256 bits of entropy. Generating the entropy is the wallet's job.
    pub fn from_entropy(entropy: &[u8; 32]) -> Result<Self, Error> {
        let m = bip39::Mnemonic::from_entropy(entropy).map_err(|_| Error::Phrase("entropy"))?;
        let mut text = Zeroizing::new(String::with_capacity(WORDS * 9));
        for (i, w) in m.words().enumerate() {
            if i > 0 {
                text.push(' ');
            }
            text.push_str(w);
        }
        Ok(Self(text))
    }

    /// The canonical phrase, for showing it to its owner once. Never log it.
    pub fn as_str(&self) -> &str {
        &self.0
    }

    /// K2: PBKDF2-HMAC-SHA512(phrase, "mnemonic", 2,048 rounds, 64 bytes). No BIP-39 passphrase.
    pub fn seed(&self) -> MasterSeed {
        self.seed_with_passphrase("")
    }

    /// BIP-39 with a passphrase; Kestrel uses only the empty one, the reference vectors "TREZOR".
    fn seed_with_passphrase(&self, passphrase: &str) -> MasterSeed {
        let mut salt = Zeroizing::new(String::with_capacity(8 + passphrase.len()));
        salt.push_str("mnemonic");
        salt.push_str(passphrase);
        let mut seed = Zeroizing::new([0u8; 64]);
        pbkdf2::pbkdf2_hmac::<Sha512>(
            self.0.as_bytes(),
            salt.as_bytes(),
            PBKDF2_ROUNDS,
            &mut *seed,
        );
        MasterSeed(seed)
    }
}

impl fmt::Debug for Phrase {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Phrase([redacted])")
    }
}

/// The 64-byte BIP-39 seed. Zeroized on drop.
pub struct MasterSeed(pub(crate) Zeroizing<[u8; 64]>);

impl MasterSeed {
    /// The seed's bytes, to keep it encrypted at rest (K5). Never log them.
    pub fn to_bytes(&self) -> Zeroizing<[u8; 64]> {
        self.0.clone()
    }

    /// A seed kept at rest (K5).
    pub fn from_bytes(bytes: &[u8; 64]) -> Self {
        Self(Zeroizing::new(*bytes))
    }
}

/// K5: the key that encrypts seeds at rest, PBKDF2-HMAC-SHA512(passphrase, salt, iterations)'s
/// first 32 bytes. The caller fixes the iteration count and draws the salt.
pub fn passphrase_key(passphrase: &str, salt: &[u8], iterations: u32) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2::pbkdf2_hmac::<Sha512>(passphrase.as_bytes(), salt, iterations, &mut *key);
    key
}

impl fmt::Debug for MasterSeed {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("MasterSeed([redacted])")
    }
}

/// An account's composite spending key (purpose `0x01`, suite `0x0001`).
pub fn account_spending_key(
    seed: &MasterSeed,
    network: Network,
    index: u32,
) -> Result<CompositeSigningKey, Error> {
    let okm = expand::<PRIVATE_KEY_LEN>(seed, Purpose::AccountSpending, network, index)?;
    CompositeSigningKey::from_bytes(&okm, CompositePurpose::AccountSpending)
}

/// An account's SLH-DSA recovery key (purpose `0x02`, suite `0x0101`).
pub fn account_recovery_key(
    seed: &MasterSeed,
    network: Network,
    index: u32,
) -> Result<SlhSigningKey, Error> {
    let okm = expand::<KEY_SEED_LEN>(seed, Purpose::AccountRecovery, network, index)?;
    Ok(SlhSigningKey::from_seed(&okm, SlhPurpose::AccountRecovery))
}

/// A validator's SLH-DSA authority key (purpose `0x03`, suite `0x0101`), from its own phrase.
pub fn validator_authority_key(
    seed: &MasterSeed,
    network: Network,
    index: u32,
) -> Result<SlhSigningKey, Error> {
    let okm = expand::<KEY_SEED_LEN>(seed, Purpose::ValidatorAuthority, network, index)?;
    Ok(SlhSigningKey::from_seed(
        &okm,
        SlhPurpose::ValidatorAuthority,
    ))
}

/// `"KESTREL-KEY" ‖ kdf_version ‖ network ‖ purpose ‖ suite u16 BE ‖ index u32 BE`.
pub(crate) fn info(network: Network, purpose: Purpose, index: u32) -> [u8; 20] {
    let (p, suite) = purpose.bytes();
    let mut i = [0u8; 20];
    i[..11].copy_from_slice(INFO_TAG);
    i[11] = KDF_VERSION;
    i[12] = network.id();
    i[13] = p;
    i[14..16].copy_from_slice(&suite.to_be_bytes());
    i[16..].copy_from_slice(&index.to_be_bytes());
    i
}

/// K3: HKDF-Expand-SHA256(HKDF-Extract-SHA256("KESTREL-KDF", seed), info, N).
fn expand<const N: usize>(
    seed: &MasterSeed,
    purpose: Purpose,
    network: Network,
    index: u32,
) -> Result<Zeroizing<[u8; N]>, Error> {
    let hk = Hkdf::<Sha256>::new(Some(HKDF_SALT), &*seed.0);
    let mut okm = Zeroizing::new([0u8; N]);
    hk.expand(&info(network, purpose, index), &mut *okm)
        .map_err(|_| Error::Kdf)?;
    Ok(okm)
}

#[cfg(test)]
#[path = "kdf_tests.rs"]
mod tests;
