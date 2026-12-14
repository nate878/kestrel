//! Block production (execution BP2, BP3): the leader's block on a held parent, from its pool in
//! BP2's order, skipping every transaction that fails V on the running state, and stopping at
//! `MAX_TXS` or `BLOCK_MAX`; empty past K heights above the committed block (F6). The built block is then certified by this store like any other, and
//! returned only if that passes (AP1; decision 0038, D-3). Writes nothing durable.

use super::{Error, Pending, Reject, Store, recent::Link};
use crate::ledger::{
    execute::{Executed, Execution, View},
    order::Order,
    validity::{self, BlockReject, Chain},
};
use commonware_cryptography::sha256::Digest;
use commonware_parallel::Strategy;
use commonware_runtime::Spawner;
use commonware_storage::translator::OrderedTranslator;
use kestrel_protocol::{
    block::{BLOCK_MAX, Block, MAX_TXS, context_digest, tx_root},
    header::{HEADER_M1, HeaderM1},
    tx::Transaction,
};

/// K: a leader builds its block empty when the block's height less the committed height
/// exceeds this (execution BP3, F6; decision 0038). It binds honest leaders only, and changes no
/// validity rule.
pub const EMPTY_PAST: u64 = 256;

/// A block's bytes before its transactions: the header's and context's lengths, the header,
/// the context and the transaction count (protocol P1).
fn base_len(context: &[u8]) -> usize {
    2 + HEADER_M1 + 2 + context.len() + 4
}

impl<E, T, S> Store<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    /// The leader's block (BP2) at `timestamp_ms` on `parent`, under the consensus `context`
    /// bytes, from `pool` in arrival order: the node's pool (`kestrel_node::pool::Pool::candidates`),
    /// which network T5 bounds to 10,000 transactions. `parent` must be the committed block or a cached
    /// one; otherwise it is `MissingAncestry`, and the node fetches the ancestry (AP5). The
    /// bytes are returned only once [`Store::certify`] has certified them, so the block is then
    /// held as any certified block is. The outer error is a storage fault or corruption.
    pub async fn build<'p>(
        self,
        chain: &Chain,
        parent: &Digest,
        context: &[u8],
        timestamp_ms: u64,
        pool: impl IntoIterator<Item = &'p Transaction>,
    ) -> Result<(Self, Result<Vec<u8>, Reject>), Error> {
        let (built, filled) = match self
            .fill(chain, parent, context, timestamp_ms, pool)
            .await?
        {
            Ok(built) => built,
            Err(r) => return Ok((self, Err(r))),
        };
        // Certified with the fill's own executed form: the leader executes once, and the block
        // still passes every certification check before it is returned (D-3 as amended).
        let (store, verdict) = self.certify_built(chain, &built, filled).await?;
        Ok((store, verdict.map(|_| built)))
    }

    /// The block's bytes: the header on `parent`, then the transactions, executed one at a time.
    /// `pool` is read only once the parent, BV1's header items and BP3 allow transactions.
    async fn fill<'p>(
        &self,
        chain: &Chain,
        parent: &Digest,
        context: &[u8],
        timestamp_ms: u64,
        pool: impl IntoIterator<Item = &'p Transaction>,
    ) -> Result<Result<(Vec<u8>, Executed), Reject>, Error> {
        let held: Option<&Pending<S>> = if *parent == self.applied.digest {
            None
        } else {
            match self.pending.values().find(|p| p.header.digest == *parent) {
                Some(p) => Some(p),
                None => {
                    let from = self.applied.height.saturating_add(1);
                    return Ok(Err(Reject::MissingAncestry { from }));
                }
            }
        };
        let parent_bytes = match held {
            Some(p) => p.block.header.clone(),
            None => self.committed_header().await?,
        };
        // A held block's header is a real block's: certified here, or committed.
        let Ok(parent_header) = HeaderM1::decode(&parent_bytes) else {
            return Err(Error::Corrupt(format!(
                "held block {parent} has no M1 header"
            )));
        };
        let Some(height) = parent_header.height.checked_add(1) else {
            return Ok(Err(Reject::Height));
        };
        // BP3: counted from the committed height, which is never above marshal's finalized one
        // (decision 0038, D-2).
        let pool = (height.saturating_sub(self.applied.height) <= EMPTY_PAST).then_some(pool);
        let Some(epoch) = chain.epoch(height) else {
            return Ok(Err(Reject::Invalid(BlockReject::Epoch)));
        };
        let zero = Digest::from([0; 32]);
        let mut block = Block {
            header: HeaderM1 {
                chain_id: chain.params().chain_id,
                height,
                epoch,
                timestamp_ms,
                parent: *parent,
                tx_root: zero,
                receipts_root: zero,
                state_root: zero,
                history_root: zero,
                next_committee: zero,
                context_digest: context_digest(context),
            },
            context: context.to_vec(),
            txs: Vec::new(),
        };
        // BV1's header and context items, before any transaction runs; the roots come after.
        let payout = match validity::check(chain, &block, &parent_header) {
            Ok(payout) => payout,
            Err(r) => return Ok(Err(Reject::Invalid(r))),
        };
        let parent_link = Link {
            digest: *parent,
            parent: parent_header.parent,
            timestamp_ms: parent_header.timestamp_ms,
        };
        let window = self.window(timestamp_ms, (parent_header.height, parent_link))?;
        let view = View {
            state: &self.state,
            parent: held.map(|p| &p.state),
        };
        let params = chain.params();
        #[cfg(any(test, feature = "test-utils"))]
        self.executed();
        let mut execution = Execution::new(&view, params, height, &payout)
            .await
            .map_err(Error::from)?;
        let mut len = base_len(context);
        for tx in Order::new(pool.into_iter().flatten()) {
            let next = len.saturating_add(4).saturating_add(tx.encoded_len());
            if block.txs.len() == MAX_TXS || next > BLOCK_MAX {
                break;
            }
            if !window.contains(&tx.recent) {
                continue;
            }
            if execution.push(tx).await.map_err(Error::from)?.is_ok() {
                block.txs.push(tx.clone());
                len = next;
            }
        }
        let executed = match execution.finish().await.map_err(Error::from)? {
            Ok(executed) => executed,
            Err(invalid) => return Ok(Err(Reject::Invalid(BlockReject::Tx(invalid)))),
        };
        let roots = match self
            .propose(parent, &executed.changes, &executed.receipts)
            .await?
        {
            Ok(roots) => roots,
            Err(r) => return Ok(Err(r)),
        };
        block.header.tx_root = tx_root(&block.txs);
        block.header.receipts_root = roots.receipts_root;
        block.header.state_root = roots.state_root;
        block.header.history_root = roots.history_root;
        Ok(block
            .encode()
            .map(|bytes| (bytes, executed))
            .map_err(Reject::Block))
    }
}
