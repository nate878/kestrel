//! K1: before the engine for epoch `e` on chain `c` starts, the signer record decides whether
//! this node votes. A retirement runs K5 before the decision returns.

use crate::Error;
use crate::record::{Binding, KEY, Record, decode_key, holds_blob};
use commonware_runtime::Supervisor;
use commonware_storage::Context;
use core::fmt;
use kestrel_crypto::composite::{CompositePurpose, CompositeSigningKey};

/// The vote journal's partition for (`chain_id`, `epoch`): unique per chain and epoch, as CW
/// requires (signer spec, Journal partition name). The node passes it to Simplex.
pub fn journal_partition(chain_id: &[u8; 32], epoch: u64) -> String {
    let mut name = String::with_capacity(6 + 64 + 21);
    name.push_str("voter-");
    for b in chain_id {
        name.push_str(&format!("{b:02x}"));
    }
    name.push_str(&format!("-{epoch}"));
    name
}

/// K1's decision.
pub enum Startup {
    /// Step 1: an empty record; run without voting.
    Observe,
    /// Step 7: vote with this key.
    Vote(Box<CompositeSigningKey>),
    /// Steps 2–6: the key is retired (K5 has run); the node exits with the reason's message.
    Retired(Reason),
}

impl fmt::Debug for Startup {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Observe => f.write_str("Observe"),
            Self::Vote(_) => f.write_str("Vote([redacted])"),
            Self::Retired(r) => write!(f, "Retired({r:?})"),
        }
    }
}

/// Why K1 retired the key.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Reason {
    /// Step 2: BINDING without KEY, an earlier retirement interrupted.
    Interrupted,
    /// Step 3: KEY without BINDING.
    Inconsistent,
    /// Step 4: BINDING names another chain.
    OtherChain,
    /// Step 5: the key voted in a later epoch than this one.
    OlderEpoch { last_voted: u64 },
    /// Step 6: the key voted in this epoch, and its journal holds no blob.
    MissingJournal { epoch: u64 },
}

impl fmt::Display for Reason {
    /// The M2 message (signer spec K5), which M1 uses unchanged.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Consensus key retired (")?;
        match self {
            Self::Interrupted => f.write_str("an interrupted retirement was completed")?,
            Self::Inconsistent => {
                f.write_str("the signer record holds a key without its binding")?
            }
            Self::OtherChain => f.write_str("the signer record is for another chain")?,
            Self::OlderEpoch { last_voted } => write!(
                f,
                "the journal or state is older than this key's last vote, in epoch {last_voted}"
            )?,
            Self::MissingJournal { epoch } => write!(f, "journal missing for epoch {epoch}")?,
        }
        f.write_str(
            "). This validator sits out until key rotation arrives in M3, or until a testnet reset.",
        )
    }
}

impl<E: Context + Supervisor> Record<E> {
    /// K1 for epoch `epoch` on chain `chain_id`, steps 1–7 in order.
    pub async fn start(&mut self, chain_id: [u8; 32], epoch: u64) -> Result<Startup, Error> {
        let reason = match (self.has_key(), self.binding) {
            (false, None) => return Ok(Startup::Observe),
            (false, Some(_)) => Reason::Interrupted,
            (true, None) => Reason::Inconsistent,
            (true, Some(b)) => match self.check(b, chain_id, epoch).await? {
                Some(reason) => reason,
                None => {
                    let key = self.key()?;
                    self.voting = true;
                    return Ok(Startup::Vote(Box::new(key)));
                }
            },
        };
        self.retire(chain_id).await?;
        Ok(Startup::Retired(reason))
    }

    /// Steps 4–6 on a voting key's BINDING: the reason to retire, if any.
    async fn check(
        &self,
        binding: Binding,
        chain_id: [u8; 32],
        epoch: u64,
    ) -> Result<Option<Reason>, Error> {
        if binding.chain_id != chain_id {
            return Ok(Some(Reason::OtherChain));
        }
        if binding.voted && binding.last_voted_epoch > epoch {
            return Ok(Some(Reason::OlderEpoch {
                last_voted: binding.last_voted_epoch,
            }));
        }
        if binding.voted
            && binding.last_voted_epoch == epoch
            && !holds_blob(&self.context, &journal_partition(&chain_id, epoch)).await?
        {
            return Ok(Some(Reason::MissingJournal { epoch }));
        }
        Ok(None)
    }

    /// KEY as a consensus signing key.
    fn key(&self) -> Result<CompositeSigningKey, Error> {
        let meta = self.meta.as_ref().ok_or(Error::Closed)?;
        let value = meta.get(&KEY).ok_or(Error::Closed)?;
        let secret = decode_key(value)?;
        CompositeSigningKey::from_bytes(&secret, CompositePurpose::ValidatorConsensus)
            .map_err(Error::Key)
    }
}

#[cfg(test)]
#[path = "start_tests.rs"]
mod tests;
