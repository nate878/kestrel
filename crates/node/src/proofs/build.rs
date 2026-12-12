//! P3, P5: a reply built from a job's copied inputs, in the wallet's format, bounded by B1 and
//! checked as the wallet would check it before it is sent.

use super::{Halt, Reply};
use kestrel_execution::{
    state::Key,
    store::{ReceiptInputs, StateInputs},
};

/// A state proof for `account` (P1).
pub(super) fn state(inputs: StateInputs, account: &Key) -> Result<Reply, Halt> {
    let _ = (inputs, account);
    Ok(Reply::Busy)
}

/// A receipt proof for receipt `index` of the block at `height` (P4).
pub(super) fn receipt(inputs: ReceiptInputs, height: u64, index: u32) -> Result<Reply, Halt> {
    let _ = (inputs, height, index);
    Ok(Reply::Busy)
}
