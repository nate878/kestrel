//! V2's lookup (execution spec; plan D-5): a block's ancestors are walked by parent link from
//! its parent, through the blocks this call executed, the cache, then the retained-block
//! archive by height, until every transaction's `recent` is found or an ancestor falls outside
//! the window. BV1's 50 ms spacing bounds the headers it reads to 12,000. PR 3's index of the
//! last hour replaces it.

use super::{Error, Pending, Reject, Store};
use crate::ledger::validity::{BlockReject, in_window};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use kestrel_protocol::{block::Block as ProtocolBlock, header::HeaderM1};
use std::collections::BTreeSet;

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// V2 for every transaction of `block` on `parent`: its `recent` is an ancestor, genesis
    /// included, less than `RECENT_MS` older than the block. A refusal names the first
    /// transaction whose `recent` is not.
    pub(super) async fn check_recent(
        &self,
        block: &ProtocolBlock,
        parent: &HeaderM1,
        lineage: &[Pending<S>],
    ) -> Result<Result<(), Reject>, Error> {
        let mut wanted: BTreeSet<Digest> = block.txs.iter().map(|tx| tx.recent).collect();
        let mut at = *parent;
        while in_window(block.header.timestamp_ms, at.timestamp_ms) {
            wanted.remove(&at.digest());
            // Nothing more is read once every `recent` is found.
            let (false, Some(height)) = (wanted.is_empty(), at.height.checked_sub(1)) else {
                break;
            };
            at = self.ancestor(height, &at.parent, lineage).await?;
        }
        Ok(
            match block.txs.iter().position(|tx| wanted.contains(&tx.recent)) {
                Some(index) => Err(Reject::Invalid(BlockReject::Recent { index })),
                None => Ok(()),
            },
        )
    }

    /// The header of the ancestor `digest` at `height`. A certified block descends from the
    /// committed one, and every cached block's parent is cached or committed, so an ancestor
    /// that is neither executed in this call nor cached is the committed block at its height,
    /// which the archive keeps (R3). Anything else is corruption.
    async fn ancestor(
        &self,
        height: u64,
        digest: &Digest,
        lineage: &[Pending<S>],
    ) -> Result<HeaderM1, Error> {
        let key = (height, *digest);
        // `lineage` is one block per height, oldest first, so its block at `height` is found by
        // offset; its digest is checked as a cached block's key is.
        let in_lineage = lineage.first().and_then(|first| {
            let offset = height.checked_sub(first.header.height)?;
            lineage.get(usize::try_from(offset).ok()?)
        });
        let held = in_lineage
            .filter(|p| (p.header.height, p.header.digest) == key)
            .or_else(|| self.pending.get(&key));
        let bytes = match held {
            Some(p) => p.block.header.clone(),
            None => match self.archive.get(height).await? {
                Some(retained) if height <= self.applied.height => retained.header,
                _ => {
                    return Err(Error::Corrupt(format!(
                        "ancestor {digest} at height {height} is neither held nor retained"
                    )));
                }
            },
        };
        match HeaderM1::decode(&bytes) {
            Ok(header) if header.digest() == *digest => Ok(header),
            _ => Err(Error::Corrupt(format!(
                "the header held for ancestor {digest} at height {height} is another block's"
            ))),
        }
    }
}
