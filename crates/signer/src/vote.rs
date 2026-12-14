//! K3: when this node's first own vote of epoch `e` is durable, BINDING records it. The write
//! runs off the voting path (the node's reporter calls it) and only moves forward.

use crate::Error;
use crate::record::{BINDING, Binding, Record};
use commonware_runtime::Supervisor;
use commonware_storage::Context;

impl<E: Context + Supervisor> Record<E> {
    /// K3: writes BINDING = (c, 1, `epoch`) when BINDING has `voted = 0` or an older epoch;
    /// otherwise writes nothing. Only the key `start` authorized (it gave `Vote`, and no
    /// retirement or new key followed) records votes.
    pub async fn record_vote(&mut self, epoch: u64) -> Result<(), Error> {
        if self.stage_vote(epoch)? {
            self.commit("record the first vote of an epoch").await?;
        }
        Ok(())
    }

    /// `record_vote`'s change, before its write. Whether it changed anything.
    pub(crate) fn stage_vote(&mut self, epoch: u64) -> Result<bool, Error> {
        self.meta_mut()?;
        let binding = match (self.voting && self.has_key(), self.binding) {
            (true, Some(b)) => b,
            _ => {
                return Err(Error::Corrupt {
                    what: "record_vote",
                    detail: "K1 has not authorized the key the record holds".into(),
                });
            }
        };
        if binding.voted && binding.last_voted_epoch >= epoch {
            return Ok(false);
        }
        let next = Binding {
            chain_id: binding.chain_id,
            voted: true,
            last_voted_epoch: epoch,
        };
        self.meta_mut()?.put(BINDING, next.encode());
        self.binding = Some(next);
        Ok(true)
    }
}

#[cfg(test)]
#[path = "vote_tests.rs"]
mod tests;
