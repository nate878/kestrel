//! Proof serving (storage spec P1–P6). Requests pass the [`Ingress`] (P2: the frame bound, the
//! aggregate rate, checks against values in memory, then a bounded queue), and the [`Service`]'s
//! builders answer them (P3–P5): each job copies its inputs out of the store at the published
//! tip, builds the proof in the wallet's format, and verifies it as the wallet would before
//! it is sent. The transport (CW's authenticated p2p, with the frame bound and channel backlog)
//! and the request and reply frames come later; here requests and replies are typed.

mod build;
mod ingress;
mod service;

#[cfg(test)]
mod build_tests;
#[cfg(test)]
mod ingress_tests;
#[cfg(test)]
mod service_tests;
#[cfg(test)]
mod tests;

pub use ingress::Ingress;
pub use service::{Job, Service};

use commonware_utils::{NZU32, sync::AsyncRwLock};
use core::{fmt, num::NonZeroU32, time::Duration};
use kestrel_execution::{state::Key, store::Store};
use std::sync::Arc;

/// A proof request frame's bound (wallet-trust B1); a larger frame is dropped undecoded.
pub const FRAME_MAX: usize = 128;
/// Frames admitted for decoding each second, all peers together (P2).
pub const ADMITTED_PER_SECOND: NonZeroU32 = NZU32!(200);
/// Proof jobs queued; a request beyond it is answered `busy` (P3).
pub const QUEUE: usize = 64;
/// Proof jobs running at once (P3).
pub const BUILDERS: usize = 2;
/// A job's deadline from admission; past it, it is dropped and answered `busy` (P3).
pub const DEADLINE: Duration = Duration::from_secs(2);

/// A decoded proof request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Request {
    /// A state proof for `account` at the published tip (P1, wallet-trust S1).
    State { account: Key },
    /// A receipt proof for receipt `index` of the block at `height` (P4, wallet-trust H1).
    Receipt { height: u64, index: u32 },
}

/// The answer to a request.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Reply {
    /// The anchor header's bytes and the proof, in the wallet's format, checked against it.
    Proof { anchor: Vec<u8>, proof: Vec<u8> },
    /// A malformed request, or a receipt index past the block's receipts.
    Invalid,
    /// Not available: above the tip, or no longer retained.
    Expired,
    /// The queue is full, or the job's deadline passed.
    Busy,
}

/// Why proof serving stops the node: the store failed, or reported corruption, while a job
/// read its inputs ("corruption stops the node"). A proof that fails its own check does not
/// stop the node; it disables proof serving on it (P5).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Halt(pub String);

impl fmt::Display for Halt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "proof serving halts the node: {}", self.0)
    }
}

impl std::error::Error for Halt {}

/// The node's store. A commit takes it exclusively, out of the `Option` and back (G2); a job
/// borrows it under the read lock for its one read at the published tip (P1). `None` only
/// after a failed commit, when the node is stopping.
pub type Shared<E, T, S> = Arc<AsyncRwLock<Option<Store<E, T, S>>>>;
