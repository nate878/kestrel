//! K5: retiring a key durably, from both of CW's copies. K6 (`rotate-key`) is M3's, with
//! rotation; it is not built (decision 0054).

use crate::Error;
use crate::record::{BINDING, Binding, KEY, Record, UNBOUND};
use commonware_runtime::Supervisor;
use commonware_storage::Context;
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
        meta.remove(&UNBOUND);
        self.unbound = false;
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
}

#[cfg(test)]
#[path = "retire_tests.rs"]
mod tests;
