//! The coded runs (PR 5c; the real node since M1 PR 6e): each member is `kestrel_node`'s
//! validator, started from its own store (`start`) with Kestrel's engine (`engine`): CW's coding
//! marshal and shard engine, `Marshaled` around the node's application, and Simplex (consensus
//! spec B1–B4). The load is real signed transfers (`load.rs`). The mock-application runs
//! (`node.rs`) stay for the safety tests.

pub mod chain;
pub mod checks;
pub mod crash;
pub mod durable;
pub mod gate;
pub mod ingress;
pub mod node;
pub mod ns;
pub mod probe;
pub mod report;
pub mod retransmit;
pub mod run;
pub mod votes;

pub use kestrel_node::block::{Block, Commit};
pub use kestrel_node::engine::EPOCH;

use crate::ledger::D;

/// A coded payload names its block by the block digest (protocol P4).
impl crate::ledger::Payload for Commit {
    fn block(&self) -> D {
        Commit::block(self)
    }
}
