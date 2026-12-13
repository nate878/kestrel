//! Members certify through their own stores (storage G1; M1 PR 2d3). A member verifying a
//! block, or proposing one, certifies its Kestrel block from the oracle on its store, with the
//! blocks above its committed tip as ancestry. It then pays simulated time for every block the
//! store executed, holding its store as a node's CPU would be busy: the deterministic runtime
//! charges nothing for CPU work, so without the charge a rebuild could never outlast
//! certification's timeout (owner, 2026-12-13: sim-only, no production path).
//!
//! The store's work runs on one worker task per member, started with the node and ended only
//! by its kill: consensus drops a verification that outlasts its timeout, and the runtime
//! aborts every task spawned under a dropped one, but a node's store work goes on.

use std::sync::Arc;
use std::time::Duration;

use commonware_consensus::Heightable as _;
use commonware_consensus::marshal::ancestry::Ancestry;
use commonware_cryptography::{Digested, Digestible as _};
use commonware_runtime::{Clock as _, Spawner as _, deterministic};
use futures::StreamExt as _;
use futures::channel::{mpsc, oneshot};
use kestrel_execution::store::{Block, Reject};

use crate::coded::block::PayBlock;
use crate::coded::exec::{Member, Oracle, charge};

/// 1.06 s for the 32 near-cap blocks executed again at depth 64, in release (decision 0037,
/// Context): the time one block near the cap takes to execute. PayBlocks are small, so this
/// is the worst case.
pub const EXEC_COST: Duration = Duration::from_millis(33);

/// How long the worker waits between looks for a store that is still opening.
const OPENING: Duration = Duration::from_millis(10);

/// The worker's answer to one certification.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Outcome {
    Certified,
    Refused,
    /// The block the ancestry stopped at is no longer held: read it down to the committed tip.
    Deeper,
}

struct Request {
    chain: Vec<Digested<PayBlock>>,
    reply: oneshot::Sender<Outcome>,
}

#[derive(Clone)]
pub struct Certifier {
    oracle: Arc<Oracle>,
    member: Member,
    requests: mpsc::UnboundedSender<Request>,
}

impl Certifier {
    /// Starts member's worker under `context`, the node's own.
    pub fn start(
        context: deterministic::Context,
        oracle: Arc<Oracle>,
        member: Member,
        cost: Duration,
    ) -> Self {
        let (requests, mut rx) = mpsc::unbounded::<Request>();
        let worker = Worker {
            oracle: oracle.clone(),
            member: member.clone(),
            cost,
        };
        context.spawn(move |context| async move {
            while let Some(Request { chain, reply }) = rx.next().await {
                let outcome = worker.serve(&context, &chain).await;
                let _ = reply.send(outcome);
            }
        });
        Self {
            oracle,
            member,
            requests,
        }
    }

    /// The member's verdict on `head` (the block, then its ancestors, newest first). Marshal's
    /// `ancestry` is read only as far as the store needs, as a node reads it (AP5): down to a
    /// block the store holds, or one at or below its committed tip; and to the committed tip
    /// if the held block is evicted before the worker runs.
    pub async fn certify(
        &self,
        context: &deterministic::Context,
        head: Vec<Digested<PayBlock>>,
        mut ancestry: impl Ancestry<PayBlock>,
    ) -> bool {
        let mut pays = head;
        let mut deeper = false;
        loop {
            let committed = self.committed(context).await;
            loop {
                let Some(last) = pays.last() else {
                    return false;
                };
                let height = last.height().get();
                if height == 0 {
                    break;
                }
                if let Some(built) = self.oracle.built(&last.digest()).await
                    && (height <= committed || (!deeper && self.holds(&built).await))
                {
                    break;
                }
                match ancestry.next().await {
                    Some(pay) => pays.push(pay),
                    None => return false,
                }
            }
            let mut chain = pays.clone();
            chain.reverse();
            let (reply, answer) = oneshot::channel();
            if self
                .requests
                .unbounded_send(Request { chain, reply })
                .is_err()
            {
                return false;
            }
            match answer.await {
                Ok(Outcome::Certified) => return true,
                Ok(Outcome::Deeper) if !deeper => deeper = true,
                _ => return false,
            }
        }
    }

    /// The member's committed height, once its store is open.
    async fn committed(&self, context: &deterministic::Context) -> u64 {
        loop {
            if let Some(tip) = self.member.tip() {
                return tip.height;
            }
            context.sleep(OPENING).await;
        }
    }

    /// Whether the member's store holds `block`: cached, or its committed tip.
    async fn holds(&self, block: &Block) -> bool {
        let slot = self.member.store.read().await;
        let Some(store) = slot.as_ref() else {
            return false;
        };
        charge(store, std::slice::from_ref(block)).await == 0
    }
}

struct Worker {
    oracle: Arc<Oracle>,
    member: Member,
    cost: Duration,
}

impl Worker {
    /// Certifies `chain`'s last block on the member's store, with the blocks of `chain` above
    /// its committed tip as ancestry, and charges the blocks the store executed: those
    /// `charge` counts, when it certifies or refuses after executing; none for a block at or
    /// below the committed tip, or a refusal of its ancestry before any execution.
    async fn serve(
        &self,
        context: &deterministic::Context,
        chain: &[Digested<PayBlock>],
    ) -> Outcome {
        let Some(mut blocks) = self.oracle.blocks(chain).await else {
            self.member.refused(Reject::ForeignBranch);
            return Outcome::Refused;
        };
        let block = blocks.pop().expect("the block itself");
        let mut slot = loop {
            let slot = self.member.store.write().await;
            if slot.is_some() {
                break slot;
            }
            drop(slot);
            context.sleep(OPENING).await;
        };
        let store = slot.take().expect("an open store");
        let committed = store.published().tip().header.height;
        let above: Vec<Block> = blocks
            .into_iter()
            .filter(|b| height_of(b) > committed)
            .collect();
        let mut path = above.clone();
        path.push(block.clone());
        let executed = match height_of(&block) > committed {
            true => charge(&store, &path).await,
            false => 0,
        };
        let (store, verdict) = store.certify_executed(block, above).await.expect("certify");
        *slot = Some(store);
        let (outcome, executed) = match verdict {
            Ok(_) => (Outcome::Certified, executed),
            Err(Reject::MissingAncestry { .. }) => (Outcome::Deeper, 0),
            Err(r @ (Reject::ForeignBranch | Reject::Height)) => {
                self.member.refused(r);
                (Outcome::Refused, 0)
            }
            Err(r) => {
                self.member.refused(r);
                (Outcome::Refused, executed)
            }
        };
        context.sleep(self.cost * executed as u32).await;
        drop(slot);
        outcome
    }
}

fn height_of(block: &Block) -> u64 {
    kestrel_protocol::header::Header::decode(&block.header)
        .expect("a built header")
        .height
}

#[cfg(test)]
#[path = "certify_tests.rs"]
mod tests;
