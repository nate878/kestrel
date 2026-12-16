//! K7 provisioning and K8's bind (signer spec; decision 0054, D-1). A key is drawn inside the
//! record, unbound; only its public key leaves. The genesis that names it is built next, and
//! `bind` writes its chain ID, on the handle `provision` returned, in the same process: a
//! reopened record has no way to bind (AR3). No function takes a secret.
//!
//! A reopened record cannot be bound; this does not compile:
//! ```compile_fail
//! # async fn reopened_record_cannot_bind<E>(record: kestrel_signer::Record<E>)
//! # where E: commonware_storage::Context + commonware_runtime::Supervisor {
//! record.bind([0; 32]).await;
//! # }
//! ```

use crate::Error;
use crate::record::PARTITION;
use crate::record::{BINDING, Binding, KEY, Record, SECRET_LEN, UNBOUND, encode_key, holds_blob};
use commonware_runtime::Supervisor;
use commonware_storage::Context;
use kestrel_crypto::composite::{CompositePublicKey, CompositePurpose, CompositeSigningKey};
use rand_core::TryCryptoRng;
use zeroize::Zeroizing;

/// A record K7 just wrote, holding KEY with UNBOUND. The only value `bind` exists on.
pub struct Provisioned<E: Context> {
    record: Record<E>,
    public: CompositePublicKey,
}

impl<E: Context + Supervisor> Provisioned<E> {
    /// The new key's public key, for the genesis that names it.
    pub fn public_key(&self) -> &CompositePublicKey {
        &self.public
    }

    /// K8: removes UNBOUND and writes BINDING = (`chain_id`, 0, 0) in one write (two syncs).
    pub async fn bind(self, chain_id: [u8; 32]) -> Result<(), Error> {
        self.bind_syncs(chain_id, 2).await
    }

    /// `bind` with only its first `syncs` syncs; tests stop there.
    pub(crate) async fn bind_syncs(
        mut self,
        chain_id: [u8; 32],
        syncs: usize,
    ) -> Result<(), Error> {
        let binding = Binding::unvoted(chain_id);
        let meta = self.record.meta_mut()?;
        meta.remove(&UNBOUND);
        meta.put(BINDING, binding.encode());
        self.record.unbound = false;
        self.record.binding = Some(binding);
        for _ in 0..syncs {
            self.record.sync("bind the key").await?;
        }
        Ok(())
    }
}

impl<E: Context + Supervisor + TryCryptoRng> Record<E> {
    /// K7: on a partition holding no blob, draws a new key and writes KEY and UNBOUND in one
    /// write (two syncs). Returns the handle `bind` needs, which exposes only the public key.
    pub async fn provision(context: E) -> Result<Provisioned<E>, Error> {
        Self::provision_syncs(context, 2).await
    }

    /// `provision` with only its first `syncs` syncs; tests stop there.
    pub(crate) async fn provision_syncs(context: E, syncs: usize) -> Result<Provisioned<E>, Error> {
        if holds_blob(&context, PARTITION).await? {
            return Err(Error::Exists);
        }
        let mut record = Self {
            meta: Some(Self::init(&context).await?),
            context,
            binding: None,
            unbound: true,
            voting: false,
        };
        let (secret, public) = record.draw()?;
        let meta = record.meta_mut()?;
        meta.put(KEY, encode_key(&secret).to_vec());
        meta.put(UNBOUND, Vec::new());
        for _ in 0..syncs {
            record.sync("provision the key").await?;
        }
        Ok(Provisioned { record, public })
    }

    /// A new random consensus key: its secret (zeroized on drop) and public key.
    pub(crate) fn draw(
        &mut self,
    ) -> Result<(Zeroizing<[u8; SECRET_LEN]>, CompositePublicKey), Error> {
        let mut secret = Zeroizing::new([0u8; SECRET_LEN]);
        self.context
            .try_fill_bytes(secret.as_mut())
            .map_err(|e| Error::Rng(e.to_string()))?;
        let key = CompositeSigningKey::from_bytes(&secret, CompositePurpose::ValidatorConsensus)
            .map_err(Error::Generate)?;
        Ok((secret, key.public_key()))
    }
}

#[cfg(test)]
#[path = "provision_tests.rs"]
mod tests;
