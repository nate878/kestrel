//! The signer record: CW `Metadata` partition `signer`, holding KEY and BINDING (signer spec,
//! Signer record). CW keeps two checksummed copies and reports corruption when both fail
//! (CW `storage/src/metadata/storage.rs`); this module adds strict decoding and refuses to
//! create a record outside provisioning (network D2; decision 0040).

use crate::Error;
use commonware_codec::RangeCfg;
use commonware_runtime::Supervisor;
use commonware_storage::Context;
use commonware_storage::metadata::{Config as MetadataConfig, Metadata};
use commonware_utils::sequence::U64;
use core::fmt;
use zeroize::Zeroizing;

/// The record's CW storage partition.
pub const PARTITION: &str = "signer";
/// KEY: `suite u16 ‖ len u16 ‖ secret[len]`.
pub(crate) const KEY: U64 = U64::new(1);
/// BINDING: `chain_id[32] ‖ voted u8 ‖ last_voted_epoch u64`, big-endian.
pub(crate) const BINDING: U64 = U64::new(2);
/// UNBOUND: empty. With KEY, a provisioned key not yet bound to a chain (K7).
pub(crate) const UNBOUND: U64 = U64::new(3);
/// MLDSA44-Ed25519-SHA512, provisional until the crypto registry.
const SUITE: u16 = 0x0001;
/// RFC 10073 SerializePrivateKey: ML-DSA seed 32 ‖ Ed25519 private key 32.
pub(crate) const SECRET_LEN: usize = 64;
const KEY_LEN: usize = 4 + SECRET_LEN;
const BINDING_LEN: usize = 32 + 1 + 8;

/// CW `Metadata`'s two copies (CW `storage/src/metadata/storage.rs`).
const BLOB_NAMES: [&[u8]; 2] = [b"left", b"right"];

pub(crate) type RawMetadata<E> = Metadata<E, U64, Vec<u8>>;

pub(crate) fn config() -> MetadataConfig<(RangeCfg<usize>, ())> {
    MetadataConfig {
        partition: PARTITION.into(),
        codec_config: ((0..=KEY_LEN).into(), ()),
    }
}

/// BINDING's value: the chain the key belongs to and the last epoch it voted in (K3).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Binding {
    pub chain_id: [u8; 32],
    pub voted: bool,
    /// 0 while `voted` is false.
    pub last_voted_epoch: u64,
}

impl Binding {
    /// BINDING = (`chain_id`, 0, 0): a key that has not voted, or a retirement's marker (K5).
    pub(crate) fn unvoted(chain_id: [u8; 32]) -> Self {
        Self {
            chain_id,
            voted: false,
            last_voted_epoch: 0,
        }
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut v = Vec::with_capacity(BINDING_LEN);
        v.extend_from_slice(&self.chain_id);
        v.push(u8::from(self.voted));
        v.extend_from_slice(&self.last_voted_epoch.to_be_bytes());
        v
    }

    fn decode(v: &[u8]) -> Result<Self, Error> {
        let corrupt = |detail: String| Error::Corrupt {
            what: "BINDING",
            detail,
        };
        let v: &[u8; BINDING_LEN] = v
            .try_into()
            .map_err(|_| corrupt(format!("{} bytes, expected {BINDING_LEN}", v.len())))?;
        let (chain, rest) = v.split_at(32);
        let (voted, epoch) = rest.split_at(1);
        let mut chain_id = [0u8; 32];
        chain_id.copy_from_slice(chain);
        let mut e = [0u8; 8];
        e.copy_from_slice(epoch);
        let last_voted_epoch = u64::from_be_bytes(e);
        let voted = match voted[0] {
            0 if last_voted_epoch == 0 => false,
            0 => return Err(corrupt(format!("voted = 0 with epoch {last_voted_epoch}"))),
            1 => true,
            other => return Err(corrupt(format!("voted = {other}"))),
        };
        Ok(Self {
            chain_id,
            voted,
            last_voted_epoch,
        })
    }
}

/// KEY's value for `secret`, zeroized on drop.
pub(crate) fn encode_key(secret: &[u8; SECRET_LEN]) -> Zeroizing<Vec<u8>> {
    let mut v = Zeroizing::new(Vec::with_capacity(KEY_LEN));
    v.extend_from_slice(&SUITE.to_be_bytes());
    v.extend_from_slice(&(SECRET_LEN as u16).to_be_bytes());
    v.extend_from_slice(secret);
    v
}

/// The secret in KEY's value, after checking its layout.
pub(crate) fn decode_key(v: &[u8]) -> Result<Zeroizing<[u8; SECRET_LEN]>, Error> {
    let corrupt = |detail: String| Error::Corrupt {
        what: "KEY",
        detail,
    };
    if v.len() != KEY_LEN {
        return Err(corrupt(format!("{} bytes, expected {KEY_LEN}", v.len())));
    }
    let suite = u16::from_be_bytes([v[0], v[1]]);
    let len = u16::from_be_bytes([v[2], v[3]]);
    if suite != SUITE || usize::from(len) != SECRET_LEN {
        return Err(corrupt(format!("suite {suite:#06x}, length {len}")));
    }
    let mut secret = Zeroizing::new([0u8; SECRET_LEN]);
    secret.copy_from_slice(&v[4..]);
    Ok(secret)
}

/// Whether `partition` holds a blob. A missing partition holds none.
pub(crate) async fn holds_blob<E: Context>(context: &E, partition: &str) -> Result<bool, Error> {
    match context.scan(partition).await {
        Ok(blobs) => Ok(!blobs.is_empty()),
        Err(commonware_runtime::Error::PartitionMissing(_)) => Ok(false),
        Err(source) => Err(Error::Storage {
            op: "scan a partition",
            source,
        }),
    }
}

/// The signer record. The node's only reader and writer of partition `signer`.
pub struct Record<E: Context> {
    pub(crate) context: E,
    /// `None` after a failed write: CW drops its handle on error.
    pub(crate) meta: Option<RawMetadata<E>>,
    pub(crate) binding: Option<Binding>,
    /// UNBOUND is present (K7): K1 stops at step 0.
    pub(crate) unbound: bool,
    /// K1 returned `Vote` for the KEY now held; cleared by retirement and by a new key (K3).
    pub(crate) voting: bool,
}

impl<E: Context + Supervisor> Record<E> {
    /// Opens a voter's record. A record that is missing, lacks one of CW's two copies, or holds
    /// neither KEY nor BINDING is `Missing`: CW's `init` would create a missing copy, and opens
    /// a lost or damaged copy as empty, while a voter's record is never empty (decision 0040).
    /// A node that does not vote has no record. Any other blob, any value the spec does not
    /// allow, or any other key, is corruption.
    pub async fn open(context: E) -> Result<Self, Error> {
        Self::check_copies(&context).await?;
        let meta = Self::init(&context).await?;
        if meta.keys().next().is_none() {
            return Err(Error::Missing);
        }
        if let Some(other) = meta
            .keys()
            .find(|k| **k != KEY && **k != BINDING && **k != UNBOUND)
        {
            return Err(Error::Corrupt {
                what: "record",
                detail: format!("unknown key {other:?}"),
            });
        }
        if let Some(v) = meta.get(&KEY) {
            decode_key(v)?;
        }
        let binding = meta.get(&BINDING).map(|v| Binding::decode(v)).transpose()?;
        let unbound = match meta.get(&UNBOUND) {
            None => false,
            Some(v) if !v.is_empty() => {
                return Err(Error::Corrupt {
                    what: "UNBOUND",
                    detail: format!("{} bytes, expected none", v.len()),
                });
            }
            Some(_) if meta.get(&KEY).is_none() || binding.is_some() => {
                return Err(Error::Corrupt {
                    what: "UNBOUND",
                    detail: "without KEY, or with BINDING".into(),
                });
            }
            Some(_) => true,
        };
        Ok(Self {
            context,
            meta: Some(meta),
            binding,
            unbound,
            voting: false,
        })
    }

    /// Both of CW's copies must exist, and nothing else, so `init` creates nothing.
    async fn check_copies(context: &E) -> Result<(), Error> {
        let names = match context.scan(PARTITION).await {
            Ok(names) => names,
            Err(commonware_runtime::Error::PartitionMissing(_)) => return Err(Error::Missing),
            Err(source) => {
                return Err(Error::Storage {
                    op: "list the signer record's copies",
                    source,
                });
            }
        };
        if let Some(stray) = names.iter().find(|n| !BLOB_NAMES.contains(&n.as_slice())) {
            return Err(Error::Corrupt {
                what: "record",
                detail: format!("unknown blob {stray:02x?}"),
            });
        }
        if names.len() != BLOB_NAMES.len() {
            return Err(Error::Missing);
        }
        Ok(())
    }

    /// CW's `init`. Corruption it reports (both copies invalid, or a value its codec refuses)
    /// is `Corrupt`, with CW's detail.
    pub(crate) async fn init(context: &E) -> Result<RawMetadata<E>, Error> {
        RawMetadata::init(context.child("metadata"), config())
            .await
            .map_err(|source| match source {
                commonware_storage::metadata::Error::Corruption(detail) => Error::Corrupt {
                    what: "record",
                    detail,
                },
                source => Error::Metadata {
                    op: "open the signer record",
                    source,
                },
            })
    }

    /// BINDING, if present.
    pub fn binding(&self) -> Option<Binding> {
        self.binding
    }

    /// Whether the record holds UNBOUND: a provisioned key not yet bound (K7).
    pub fn is_unbound(&self) -> bool {
        self.unbound
    }

    /// KEY's public key, for tests.
    #[cfg(test)]
    pub(crate) fn stored_public(
        &self,
    ) -> Result<kestrel_crypto::composite::CompositePublicKey, Error> {
        let value = self
            .meta
            .as_ref()
            .and_then(|m| m.get(&KEY))
            .ok_or(Error::Closed)?;
        let secret = decode_key(value)?;
        kestrel_crypto::composite::CompositeSigningKey::from_bytes(
            &secret,
            kestrel_crypto::composite::CompositePurpose::ValidatorConsensus,
        )
        .map(|k| k.public_key())
        .map_err(Error::Key)
    }

    /// Whether the record holds KEY.
    pub fn has_key(&self) -> bool {
        self.meta.as_ref().is_some_and(|m| m.get(&KEY).is_some())
    }

    pub(crate) fn meta_mut(&mut self) -> Result<&mut RawMetadata<E>, Error> {
        self.meta.as_mut().ok_or(Error::Closed)
    }

    /// Writes the record: two syncs, so both of CW's copies hold it and one damaged copy rolls
    /// nothing back (signer spec, Writes). CW's sync writes the older copy each time.
    pub(crate) async fn commit(&mut self, op: &'static str) -> Result<(), Error> {
        self.sync(op).await?;
        self.sync(op).await
    }

    /// Syncs the record; on error the handle is gone and every later call is `Closed`.
    pub(crate) async fn sync(&mut self, op: &'static str) -> Result<(), Error> {
        let meta = self.meta.take().ok_or(Error::Closed)?;
        let meta = meta
            .sync()
            .await
            .map_err(|source| Error::Metadata { op, source })?;
        self.meta = Some(meta);
        Ok(())
    }
}

impl<E: Context> fmt::Debug for Record<E> {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("Record")
            .field(
                "has_key",
                &self.meta.as_ref().map(|m| m.get(&KEY).is_some()),
            )
            .field("binding", &self.binding)
            .field("unbound", &self.unbound)
            .finish_non_exhaustive()
    }
}

#[cfg(test)]
#[path = "record_tests.rs"]
pub(crate) mod tests;
