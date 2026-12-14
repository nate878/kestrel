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
    /// K5. Removes KEY (writing BINDING = (`chain_id`, 0, 0) if absent) and syncs, then syncs
    /// again so CW's older copy is rewritten without KEY too. On a record already holding
    /// BINDING without KEY it runs the second sync only. The in-memory key is dropped with the
    /// removed value.
    pub async fn retire(&mut self, chain_id: [u8; 32]) -> Result<(), Error> {
        if self.has_key() {
            self.retire_step1(chain_id).await?;
        }
        self.sync("retire the key in the older copy").await
    }

    /// K5 step 1 alone; `retire` and tests that stop between the two syncs call it.
    pub(crate) async fn retire_step1(&mut self, chain_id: [u8; 32]) -> Result<(), Error> {
        let meta = self.meta_mut()?;
        drop(meta.remove(&KEY).map(Zeroizing::new));
        if self.binding.is_none() {
            let marker = Binding::unvoted(chain_id);
            self.meta_mut()?.put(BINDING, marker.encode());
            self.binding = Some(marker);
        }
        self.sync("retire the key").await
    }

    /// K6 steps 1–3: retires any KEY (or finishes an interrupted retirement), then writes a new
    /// random key with BINDING = (`chain_id`, 0, 0) in one sync. Provisioning calls it on a new
    /// record. Returns the new public key.
    pub async fn new_key(&mut self, chain_id: [u8; 32]) -> Result<CompositePublicKey, Error>
    where
        E: TryCryptoRng,
    {
        let public = self.stage_new_key(chain_id).await?;
        self.sync("write the new key").await?;
        Ok(public)
    }

    /// `new_key` up to its final sync; tests stop here.
    pub(crate) async fn stage_new_key(
        &mut self,
        chain_id: [u8; 32],
    ) -> Result<CompositePublicKey, Error>
    where
        E: TryCryptoRng,
    {
        self.meta_mut()?;
        if self.has_key() || self.binding.is_some() {
            self.retire(chain_id).await?;
        }
        let mut secret = Zeroizing::new([0u8; SECRET_LEN]);
        self.context
            .try_fill_bytes(secret.as_mut())
            .map_err(|_| Error::Rng)?;
        let key = CompositeSigningKey::from_bytes(&secret, CompositePurpose::ValidatorConsensus)
            .map_err(Error::Key)?;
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
