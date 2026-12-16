//! Wallet keys at rest (decision 0054 D-5; crypto K5). The two seeds, the spending phrase's and
//! the recovery phrase's (the same phrase's when there is no separate one), are sealed under a
//! passphrase in one record of CW `Metadata` partition `wallet-keys`, whose sync is the one
//! commit point. The account's address is beside it in clear (key 2), so the commands that only
//! read the chain need no passphrase (owner, 2026-12-16). The wallet holds one account: index 0 on the testnet (D-7).
//!
//! Record (175 bytes): `"KESTREL-WALLET"` ‖ version 0x01 ‖ salt (16) ‖ ciphertext (128) ‖ tag
//! (16). The key is PBKDF2-HMAC-SHA512(passphrase, salt, [`PASSPHRASE_ITERATIONS`]) (K5),
//! drawn into CW's `ChaCha20Poly1305` as CUPS draws its ciphers: `Cipher::random` from a
//! transcript's noise. A fresh salt per write gives a fresh key, so the counter nonce starts at
//! zero safely. The magic, version and salt are the associated data.
//!
//! A wallet with no passphrase (owner, 2026-12-16; release builds after a warning, devnet
//! builds always) keeps the seeds unsealed: `"KESTREL-WALLET"` ‖ version 0x02 ‖ the 128 seed
//! bytes (143 bytes), protected only by the owner-only wallet directory.

use core::fmt;

use commonware_cryptography::transcript::{Transcript, Version};
use commonware_cryptography::{ChaCha20Poly1305, Cipher as _};
use commonware_math::algebra::Random as _;
use commonware_storage::metadata::{Config, Error as MetaError, Metadata};
use commonware_utils::sequence::{FixedBytes, U64};
use kestrel_crypto::address::Address;
use kestrel_crypto::composite::CompositeSigningKey;
use kestrel_crypto::kdf::{
    MasterSeed, Network, Phrase, account_recovery_key, account_spending_key, passphrase_key,
};
use zeroize::Zeroizing;

pub const PARTITION: &str = "wallet-keys";
/// The owner's floor (OWASP; decision 0054): never lower.
pub const PASSPHRASE_ITERATIONS: u32 = 210_000;
const RECORD: u64 = 1;
/// The account's 32-byte address hash, in clear.
const ADDRESS: u64 = 2;
const MAGIC: &[u8; 14] = b"KESTREL-WALLET";
const VERSION: u8 = 0x01;
/// The unsealed record's version: no passphrase.
const VERSION_PLAIN: u8 = 0x02;
const SALT_LEN: usize = 16;
const SEED_LEN: usize = 64;
const PLAIN_LEN: usize = 2 * SEED_LEN;
const TAG_LEN: usize = 16;
const AAD_LEN: usize = MAGIC.len() + 1 + SALT_LEN;
pub const RECORD_LEN: usize = AAD_LEN + PLAIN_LEN + TAG_LEN;
/// The unsealed record: magic, version, the seeds.
const PLAIN_RECORD_LEN: usize = MAGIC.len() + 1 + PLAIN_LEN;
const NAMESPACE: &[u8] = b"KESTREL-WALLET-KEYS";
const CIPHER: &[u8] = b"cipher";
/// The one account a wallet holds (D-7).
const ACCOUNT: u32 = 0;

#[derive(Debug)]
pub enum Error {
    /// No wallet has been created or restored here.
    NoWallet,
    /// A wallet exists here already; it is never replaced.
    Exists,
    /// The passphrase does not open the record (or its ciphertext is damaged: an authenticated
    /// cipher cannot tell the two apart).
    WrongPassphrase,
    /// The record is not one this wallet writes: the command stops.
    Corrupt(String),
    Metadata {
        op: &'static str,
        source: MetaError,
    },
    Key(kestrel_crypto::Error),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::NoWallet => f.write_str("there is no wallet here yet"),
            Self::Exists => f.write_str("a wallet already exists here"),
            Self::WrongPassphrase => f.write_str("wrong passphrase"),
            Self::Corrupt(what) => write!(f, "the wallet's keys are damaged: {what}"),
            Self::Metadata { op, source } => write!(f, "cannot {op}: {source}"),
            Self::Key(e) => write!(f, "cannot derive the wallet's keys: {e}"),
        }
    }
}

/// The wallet's two seeds. Neither is ever formatted.
pub struct Keys {
    spending: MasterSeed,
    recovery: MasterSeed,
}

impl fmt::Debug for Keys {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Keys([redacted])")
    }
}

type Store<E> = Metadata<E, U64, Vec<u8>>;

async fn init<E: commonware_storage::Context>(context: E) -> Result<Store<E>, Error> {
    let config = Config {
        partition: PARTITION.into(),
        codec_config: ((0..=RECORD_LEN).into(), ()),
    };
    Store::init(context, config)
        .await
        .map_err(|source| match source {
            MetaError::Corruption(detail) => Error::Corrupt(format!("{PARTITION}: {detail}")),
            source => Error::Metadata {
                op: "open the wallet's keys",
                source,
            },
        })
}

/// The committed record and address, if any: the partition holds no key, or exactly those two.
fn record<E: commonware_storage::Context>(
    store: &Store<E>,
) -> Result<Option<(&Vec<u8>, Address)>, Error> {
    let keys: Vec<_> = store.keys().take(3).collect();
    if keys.is_empty() {
        return Ok(None);
    }
    let (record, address) = (U64::new(RECORD), U64::new(ADDRESS));
    match (keys.len(), store.get(&record), store.get(&address)) {
        (2, Some(sealed), Some(hash)) => {
            let hash: [u8; 32] = hash
                .as_slice()
                .try_into()
                .map_err(|_| Error::Corrupt("the address is not 32 bytes".into()))?;
            Ok(Some((sealed, Address::from_hash(hash))))
        }
        _ => Err(Error::Corrupt(format!(
            "{PARTITION} does not hold exactly the record and the address"
        ))),
    }
}

/// Puts the sealed record without syncing: nothing is durable until the caller syncs.
pub(crate) async fn stage<E>(
    mut context: E,
    passphrase: Option<&str>,
    spending: &Phrase,
    recovery: Option<&Phrase>,
) -> Result<(Store<E>, Address), Error>
where
    E: commonware_storage::Context + rand_core::CryptoRng,
{
    let mut salt = [0u8; SALT_LEN];
    context.fill_bytes(&mut salt);
    let mut store = init(context).await?;
    if record(&store)?.is_some() {
        return Err(Error::Exists);
    }
    let spending = spending.seed();
    let recovery = recovery.map_or_else(|| spending.to_bytes(), |p| p.seed().to_bytes());
    let recovery = MasterSeed::from_bytes(&recovery);
    let record = match passphrase {
        Some(passphrase) => seal(
            &spending,
            &recovery,
            passphrase,
            &salt,
            PASSPHRASE_ITERATIONS,
        )?,
        None => {
            let mut record = Vec::with_capacity(PLAIN_RECORD_LEN);
            record.extend_from_slice(MAGIC);
            record.push(VERSION_PLAIN);
            record.extend_from_slice(&*spending.to_bytes());
            record.extend_from_slice(&*recovery.to_bytes());
            record
        }
    };
    let keys = Keys { spending, recovery };
    let address = keys.address()?;
    store.put(U64::new(RECORD), record);
    store.put(U64::new(ADDRESS), address.hash().to_vec());
    Ok((store, address))
}

/// The record for `spending` and `recovery` under `passphrase`, `salt` and `iterations`.
pub(crate) fn seal(
    spending: &MasterSeed,
    recovery: &MasterSeed,
    passphrase: &str,
    salt: &[u8; SALT_LEN],
    iterations: u32,
) -> Result<Vec<u8>, Error> {
    let aad = aad(salt);
    let mut plain = Zeroizing::new(Vec::with_capacity(PLAIN_LEN));
    plain.extend_from_slice(&*spending.to_bytes());
    plain.extend_from_slice(&*recovery.to_bytes());
    let (_, tag) = cipher(passphrase, salt, iterations)
        .seal(&aad, &mut plain)
        .ok_or_else(|| Error::Corrupt("the cipher refused to seal".into()))?;
    let mut record = aad.to_vec();
    record.extend_from_slice(&plain);
    record.extend_from_slice(tag.as_ref());
    Ok(record)
}

fn aad(salt: &[u8; SALT_LEN]) -> [u8; AAD_LEN] {
    let mut aad = [0u8; AAD_LEN];
    aad[..MAGIC.len()].copy_from_slice(MAGIC);
    aad[MAGIC.len()] = VERSION;
    aad[MAGIC.len() + 1..].copy_from_slice(salt);
    aad
}

fn cipher(passphrase: &str, salt: &[u8], iterations: u32) -> ChaCha20Poly1305 {
    let key = passphrase_key(passphrase, salt, iterations);
    let mut transcript = Transcript::new(NAMESPACE, Version::V1);
    transcript.commit(&key[..]);
    ChaCha20Poly1305::random(transcript.noise(CIPHER))
}

/// The record's version, after checking its magic and its length for that version.
fn version(record: &[u8]) -> Result<u8, Error> {
    if record.len() <= MAGIC.len() || &record[..MAGIC.len()] != MAGIC {
        return Err(Error::Corrupt("the record is not a wallet's".into()));
    }
    let version = record[MAGIC.len()];
    let len = match version {
        VERSION => RECORD_LEN,
        VERSION_PLAIN => PLAIN_RECORD_LEN,
        v => {
            return Err(Error::Corrupt(format!(
                "the record's version {v} is not {VERSION} or {VERSION_PLAIN}"
            )));
        }
    };
    if record.len() != len {
        return Err(Error::Corrupt("the record is not a wallet's".into()));
    }
    Ok(version)
}

/// The seeds of a sealed record (its length and version already checked).
fn unseal(record: &[u8], passphrase: &str) -> Result<Zeroizing<Vec<u8>>, Error> {
    let (aad, rest) = record.split_at(AAD_LEN);
    let (cipher_text, tag) = rest.split_at(PLAIN_LEN);
    let tag = FixedBytes::<TAG_LEN>::new(
        tag.try_into()
            .map_err(|_| Error::Corrupt("the record's tag".into()))?,
    );
    let mut plain = Zeroizing::new(cipher_text.to_vec());
    cipher(passphrase, &aad[MAGIC.len() + 1..], PASSPHRASE_ITERATIONS)
        .open(aad, &mut plain, &tag)
        .ok_or(Error::WrongPassphrase)?;
    Ok(plain)
}

impl Keys {
    /// Seals the spending phrase's seed and the recovery phrase's (or the spending phrase's,
    /// with no separate one) under `passphrase`, with a fresh salt, and commits them with one
    /// Metadata sync. An existing wallet is refused, never replaced. Returns the address.
    pub async fn create<E>(
        context: E,
        passphrase: Option<&str>,
        spending: &Phrase,
        recovery: Option<&Phrase>,
    ) -> Result<Address, Error>
    where
        E: commonware_storage::Context + rand_core::CryptoRng,
    {
        let (store, address) = stage(context, passphrase, spending, recovery).await?;
        // Two syncs: CW writes each to the other copy, so both hold the record and a damaged
        // copy is recovered from the other, never read as an empty store (W2's revocation
        // commits; signer K5 step 2).
        let save = |source| Error::Metadata {
            op: "save the wallet's keys",
            source,
        };
        let store = store.sync().await.map_err(save)?;
        store.sync().await.map_err(save)?;
        Ok(address)
    }

    /// Whether a wallet's record is committed here.
    pub async fn exists<E: commonware_storage::Context>(context: E) -> Result<bool, Error> {
        Ok(record(&init(context).await?)?.is_some())
    }

    /// The account's address, read in clear without the passphrase.
    pub async fn address_only<E: commonware_storage::Context>(
        context: E,
    ) -> Result<Address, Error> {
        let store = init(context).await?;
        Ok(record(&store)?.ok_or(Error::NoWallet)?.1)
    }

    /// Whether the committed wallet is sealed under a passphrase.
    pub async fn sealed<E: commonware_storage::Context>(context: E) -> Result<bool, Error> {
        let store = init(context).await?;
        let (record, _) = record(&store)?.ok_or(Error::NoWallet)?;
        Ok(version(record)? == VERSION)
    }

    /// Opens the committed record: under `passphrase` if it is sealed, with none if it is not
    /// (a passphrase given for an unsealed wallet, or none for a sealed one, is a wrong
    /// passphrase). The address in clear must be the one the seeds derive, or the wallet is
    /// corrupt.
    pub async fn open<E: commonware_storage::Context>(
        context: E,
        passphrase: Option<&str>,
    ) -> Result<Self, Error> {
        let store = init(context).await?;
        let (record, address) = record(&store)?.ok_or(Error::NoWallet)?;
        let plain = match (version(record)?, passphrase) {
            (VERSION_PLAIN, None) => Zeroizing::new(record[MAGIC.len() + 1..].to_vec()),
            (VERSION, Some(passphrase)) => unseal(record, passphrase)?,
            _ => return Err(Error::WrongPassphrase),
        };
        let seed = |at: usize| {
            let mut bytes = Zeroizing::new([0u8; SEED_LEN]);
            bytes.copy_from_slice(&plain[at..at + SEED_LEN]);
            MasterSeed::from_bytes(&bytes)
        };
        let keys = Self {
            spending: seed(0),
            recovery: seed(SEED_LEN),
        };
        if keys.address()? != address {
            return Err(Error::Corrupt("the address does not match the keys".into()));
        }
        Ok(keys)
    }

    /// The account's address: its spending key and its recovery key's fingerprint (crypto A1).
    pub fn address(&self) -> Result<Address, Error> {
        let recovery =
            account_recovery_key(&self.recovery, Network::Testnet, ACCOUNT).map_err(Error::Key)?;
        Ok(Address::wallet_account(
            &self.spending_key()?.public_key(),
            &recovery.public_key(),
        ))
    }

    /// The account's keys as its first transaction carries them (decision 0039): the spending
    /// public key and the recovery key's fingerprint.
    pub fn tx_keys(&self) -> Result<kestrel_protocol::tx::Keys, Error> {
        let recovery =
            account_recovery_key(&self.recovery, Network::Testnet, ACCOUNT).map_err(Error::Key)?;
        Ok(kestrel_protocol::tx::Keys {
            public_key: *self.spending_key()?.public_key().as_bytes(),
            recovery: kestrel_crypto::address::fingerprint(&recovery.public_key()),
        })
    }

    /// The account's composite spending key.
    pub fn spending_key(&self) -> Result<CompositeSigningKey, Error> {
        account_spending_key(&self.spending, Network::Testnet, ACCOUNT).map_err(Error::Key)
    }
}

#[cfg(test)]
#[path = "keys_tests.rs"]
mod tests;
