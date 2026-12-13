//! The coded runs' application (PR 5c): builds dummy-payload blocks at the design's pace and
//! size, and executes nothing. CW's `Marshaled` wraps it, so coding, shard checks, block
//! storage and certification are CW's own.
//!
//! Load model: payment k arrives at the leader at `k / rate` seconds after the run starts. A
//! block carries every payment that arrived since its parent's, up to `MAX_PAYMENTS`; the rest
//! wait for the next block. The leader proposes no sooner than `interval` after its parent was
//! built (design "Block time under load": 250 ms; "Idle behaviour": an empty block every 2 s).

use std::sync::Arc;
use std::time::{Duration, UNIX_EPOCH};

use commonware_actor::Feedback;
use commonware_consensus::marshal::Update;
use commonware_consensus::marshal::ancestry::Ancestry;
use commonware_consensus::{Application, Heightable as _, Reporter};
use commonware_cryptography::{Digested, Digestible as _};
use commonware_runtime::{Clock as _, deterministic};
use commonware_utils::Acknowledgement as _;
use futures::StreamExt as _;
use kestrel_consensus::scheme::Scheme;

use crate::coded::block::{
    Commit, Ctx, MAX_PAYMENTS, PAYMENT_BYTES, PAYMENT_WITH_KEYS_BYTES, PayBlock,
};
use crate::ledger::Ledger;
use crate::meter::{Built, Meter, ms};

/// The offered load.
#[derive(Clone, Copy, Debug)]
pub struct Load {
    /// Payments per second arriving at leaders.
    pub rate: u64,
    /// The shortest time from a parent's build to its child's.
    pub interval: Duration,
    /// Wire bytes per payment (`block::PAYMENT_BYTES`, or `PAYMENT_WITH_KEYS_BYTES` when every
    /// payment carries its sender's keys).
    pub payment_bytes: u32,
}

impl Load {
    /// T10 "idle": no payments, an empty block every 2 s.
    pub const IDLE: Self = Self {
        rate: 0,
        interval: Duration::from_secs(2),
        payment_bytes: PAYMENT_BYTES,
    };
    /// T10 "loaded": 300 payments/s, blocks every 250 ms.
    pub const LOADED: Self = Self {
        rate: 300,
        interval: Duration::from_millis(250),
        payment_bytes: PAYMENT_BYTES,
    };
    /// As `LOADED`, every payment carrying its sender's public keys.
    pub const LOADED_WITH_KEYS: Self = Self {
        payment_bytes: PAYMENT_WITH_KEYS_BYTES,
        ..Self::LOADED
    };
}

#[derive(Clone)]
pub struct PayApp {
    pub context: Arc<deterministic::Context>,
    pub node: usize,
    pub load: Load,
    /// When payments start arriving (ms).
    pub start: u64,
    pub meter: Meter,
    pub ledger: Ledger<Commit>,
    /// When set, each finalized block goes to the member's executor, which acknowledges it
    /// once committed (`exec.rs`).
    pub exec: Option<futures::channel::mpsc::UnboundedSender<crate::coded::exec::Delivery>>,
    /// When set, the member certifies each block it verifies or proposes through its store
    /// (`certify.rs`).
    pub certify: Option<crate::coded::certify::Certifier>,
}

impl Application<deterministic::Context> for PayApp {
    type SigningScheme = Scheme;
    type Context = Ctx;
    type Block = PayBlock;
    type Input = ();

    async fn propose(
        &mut self,
        (context, consensus): (deterministic::Context, Ctx),
        mut ancestry: impl Ancestry<PayBlock>,
        _: (),
    ) -> Option<Digested<PayBlock>> {
        let parent_block = ancestry.next().await?;
        let parent_digest = parent_block.digest();
        let parent = parent_block.inner();
        let due = UNIX_EPOCH + Duration::from_millis(parent.timestamp) + self.load.interval;
        if context.current() < due {
            context.sleep_until(due).await;
        }
        let now = ms(context.current());
        let arrived = self.load.rate * now.saturating_sub(self.start) / 1000;
        let pending = arrived.saturating_sub(parent.cumulative);
        let payments = u32::try_from(pending.min(u64::from(MAX_PAYMENTS))).unwrap_or(0);
        let view = consensus.round.view();
        let block = PayBlock::new(
            consensus,
            parent_digest,
            parent.height().next(),
            now,
            parent.cumulative + u64::from(payments),
            payments,
            self.load.payment_bytes,
        );
        let digest = block.digest();
        self.meter.built(
            digest,
            Built {
                view: view.get(),
                by: self.node,
                at: now,
                before: parent.cumulative,
                payments,
            },
        );
        self.ledger.record_parent(digest, (view, parent_digest));
        let block = Digested::precomputed(block, digest);
        // The leader executes the block it builds, and proposes nothing its store refuses.
        if let Some(certify) = &self.certify {
            let head = vec![block.clone(), parent_block.clone()];
            if !certify.certify(&context, head, ancestry).await {
                return None;
            }
        }
        Some(block)
    }

    async fn verify(
        &mut self,
        (context, _): (deterministic::Context, Ctx),
        mut ancestry: impl Ancestry<PayBlock>,
    ) -> bool {
        let (Some(block), Some(parent)) = (ancestry.next().await, ancestry.next().await) else {
            return false;
        };
        if !block.inner().extends(parent.inner()) {
            return false;
        }
        match &self.certify {
            Some(certify) => {
                certify
                    .certify(&context, vec![block, parent], ancestry)
                    .await
            }
            None => true,
        }
    }
}

/// Marshal's delivery of each finalized block, in height order, once it is stored.
impl Reporter for PayApp {
    type Activity = Update<PayBlock>;

    fn report(&mut self, activity: Self::Activity) -> Feedback {
        if let Update::Block(block, ack) = activity {
            self.meter
                .delivered(self.node, block.digest(), self.context.current());
            match &self.exec {
                // Marshal bounds the deliveries awaiting acknowledgement (`max_pending_acks`).
                Some(exec) => {
                    let _ = exec.unbounded_send((block, ack));
                }
                None => ack.acknowledge(),
            }
        }
        Feedback::Ok
    }
}
