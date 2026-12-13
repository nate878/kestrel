//! Members certify through their own stores (storage G1; M1 PR 2d3). A member verifying a
//! block, or proposing one, certifies its Kestrel block from the oracle on its store, with the
//! blocks above its committed tip as ancestry. It then pays simulated time for every block the
//! store executed, holding its store as a node's CPU would be busy: the deterministic runtime
//! charges nothing for CPU work, so without the charge a rebuild could never outlast
//! certification's timeout (owner, 2026-12-13: sim-only, no production path).

use std::sync::Arc;
use std::time::Duration;

use commonware_consensus::Heightable as _;
use commonware_consensus::marshal::ancestry::Ancestry;
use commonware_cryptography::{Digested, Digestible as _};
use commonware_runtime::{Clock as _, Spawner as _, Supervisor as _, deterministic};
use futures::StreamExt as _;
use kestrel_execution::store::Reject;

use crate::coded::block::PayBlock;
use crate::coded::exec::{Member, Oracle, charge};

/// 1.06 s for the 32 near-cap blocks executed again at depth 64, in release (decision 0037,
/// Context): the time one block near the cap takes to execute. PayBlocks are small, so this
/// is the worst case.
pub const EXEC_COST: Duration = Duration::from_millis(33);

#[derive(Clone)]
pub struct Certifier {
    pub oracle: Arc<Oracle>,
    pub member: Member,
    pub cost: Duration,
}

impl Certifier {
    /// The member's verdict on `head` (the block, then its ancestors, newest first), read
    /// further from `ancestry` down to a block at or below its committed tip that the oracle
    /// has built. A store not yet open certifies nothing.
    pub async fn certify(
        &self,
        context: &deterministic::Context,
        head: Vec<Digested<PayBlock>>,
        mut ancestry: impl Ancestry<PayBlock>,
    ) -> bool {
        let Some(committed) = self.member.tip().map(|tip| tip.height) else {
            return true;
        };
        let mut pays = head;
        loop {
            let Some(last) = pays.last() else {
                return false;
            };
            let height = last.height().get();
            if height == 0 {
                break;
            }
            // Read only as far as the store needs, as a node does (AP5): down to a block it
            // holds, or one at or below its committed tip.
            if let Some(built) = self.oracle.built(&last.digest()).await
                && (height <= committed || self.holds(&built).await)
            {
                break;
            }
            match ancestry.next().await {
                Some(pay) => pays.push(pay),
                None => return false,
            }
        }
        pays.reverse();
        let Some(mut blocks) = self.oracle.blocks(&pays).await else {
            self.member.refused(Reject::ForeignBranch);
            return false;
        };
        let block = blocks.pop().expect("the block itself");
        let above: Vec<_> = blocks
            .into_iter()
            .filter(|b| height_of(b) > committed)
            .collect();

        // In its own task: consensus drops a verification that outlasts its timeout, and
        // the store's work must finish anyway, as a node's would.
        let member = self.member.clone();
        let cost = self.cost;
        let work = context.child("certify").spawn(move |context| async move {
            let mut slot = member.store.write().await;
            let Some(store) = slot.take() else {
                return true;
            };
            let mut chain = above.clone();
            chain.push(block.clone());
            let executed = charge(&store, &chain).await;
            let (store, verdict) = store.certify_executed(block, above).await.expect("certify");
            *slot = Some(store);
            context.sleep(cost * executed as u32).await;
            drop(slot);
            match verdict {
                Ok(_) => true,
                Err(r) => {
                    member.refused(r);
                    false
                }
            }
        });
        work.await.unwrap_or(false)
    }
}

impl Certifier {
    /// Whether the member's store holds `block`: cached, or its committed tip.
    async fn holds(&self, block: &kestrel_execution::store::Block) -> bool {
        let slot = self.member.store.read().await;
        let Some(store) = slot.as_ref() else {
            return false;
        };
        charge(store, std::slice::from_ref(block)).await == 0
    }
}

fn height_of(block: &kestrel_execution::store::Block) -> u64 {
    kestrel_protocol::header::Header::decode(&block.header)
        .expect("a built header")
        .height
}
