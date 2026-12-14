//! K5: retiring a key durably, from both of CW's copies. K6 steps 1–3: a new key that never
//! reuses an old one. Rotation's authorization (K6 step 4) is M3's.

use crate::Error;
use crate::record::{BINDING, Binding, KEY, Record, SECRET_LEN, encode_key};
use commonware_runtime::Supervisor;
use commonware_storage::Context;
use kestrel_crypto::composite::{CompositePublicKey, CompositePurpose, CompositeSigningKey};
use rand_core::TryCryptoRng;
use zeroize::Zeroizing;

impl<E: Context + Supervisor> Record<E> {
    /// K5. Removes KEY (writing BINDING = (`chain_id`, 0, 0) if absent) and writes the record,
    /// so neither copy keeps KEY. On a record already holding BINDING without KEY it writes the
    /// record again, finishing a retirement a stop interrupted. The removed value is zeroized.
    pub async fn retire(&mut self, chain_id: [u8; 32]) -> Result<(), Error> {
        self.stage_retire(chain_id)?;
        self.commit("retire the key").await
    }

    /// `retire`'s change to the record, before its write.
    fn stage_retire(&mut self, chain_id: [u8; 32]) -> Result<(), Error> {
        self.voting = false;
        let meta = self.meta_mut()?;
        drop(meta.remove(&KEY).map(Zeroizing::new));
        if self.binding.is_none() {
            let marker = Binding::unvoted(chain_id);
            self.meta_mut()?.put(BINDING, marker.encode());
            self.binding = Some(marker);
        }
        Ok(())
    }

    /// `retire` stopped between its two syncs, for tests.
    #[cfg(test)]
    pub(crate) async fn retire_one_sync(&mut self, chain_id: [u8; 32]) -> Result<(), Error> {
        self.stage_retire(chain_id)?;
        self.sync("retire the key").await
    }

    /// K6 steps 1–3: retires any KEY (or finishes an interrupted retirement), then writes a new
    /// random key with BINDING = (`chain_id`, 0, 0) in one write. Provisioning calls it on a new
    /// record. Returns the new public key.
    pub async fn new_key(&mut self, chain_id: [u8; 32]) -> Result<CompositePublicKey, Error>
    where
        E: TryCryptoRng,
    {
        let public = self.stage_new_key(chain_id).await?;
        self.commit("write the new key").await?;
        Ok(public)
    }

    /// `new_key` up to its write; tests stop here.
    pub(crate) async fn stage_new_key(
        &mut self,
        chain_id: [u8; 32],
    ) -> Result<CompositePublicKey, Error>
    where
        E: TryCryptoRng,
    {
        self.meta_mut()?;
        self.voting = false;
        if self.has_key() || self.binding.is_some() {
            self.retire(chain_id).await?;
        }
        let mut secret = Zeroizing::new([0u8; SECRET_LEN]);
        self.context
            .try_fill_bytes(secret.as_mut())
            .map_err(|e| Error::Rng(e.to_string()))?;
        let key = CompositeSigningKey::from_bytes(&secret, CompositePurpose::ValidatorConsensus)
            .map_err(Error::Generate)?;
        let binding = Binding::unvoted(chain_id);
        let meta = self.meta_mut()?;
        meta.put(KEY, encode_key(&secret).to_vec());
        meta.put(BINDING, binding.encode());
        self.binding = Some(binding);
        Ok(key.public_key())
    }
}

#[cfg(test)]
#[path = "retire_tests.rs"]
mod tests;
