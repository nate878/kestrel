//! Kestrel Patch 5: test-only hooks for L3 (consensus spec "L3 recovery checks"): a switch
//! that turns L3 off, a log of the views each voter reported stalled, and a log of the
//! certificates Patch 3 counts as delivered for a stalled ask. They exist only with the
//! `kestrel-test-l3` feature, which Kestrel's simulation enables as a dev-dependency, and a
//! build without debug assertions refuses the feature.
//!
//! All three are per thread: the deterministic runtime runs every task of a run on the thread
//! that starts it, so tests in parallel threads do not see each other's. The logs grow until a
//! test takes them.

#[cfg(not(debug_assertions))]
compile_error!("kestrel-test-l3 is a test-only feature and must not reach a release build");

use std::cell::{Cell, RefCell};

/// A certificate Patch 3's resolver counted (`kestrel_l3_recovered_total`) as the first
/// delivered for an open stalled ask.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Recovery {
    /// The signer index of the node whose resolver counted it.
    pub signer: Option<u32>,
    /// The stalled view the ask was for.
    pub stalled: u64,
    /// The certificate, encoded.
    pub certificate: Vec<u8>,
}

/// A view a voter reported stalled to its resolver (Patch 3's `Stalled` message), whether or
/// not L3 then acted on it.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Stall {
    /// The signer index of the node whose voter reported it.
    pub signer: Option<u32>,
    /// The stalled view.
    pub view: u64,
}

thread_local! {
    static L3_OFF: Cell<bool> = const { Cell::new(false) };
    static STALLS: RefCell<Vec<Stall>> = const { RefCell::new(Vec::new()) };
    static RECOVERIES: RefCell<Vec<Recovery>> = const { RefCell::new(Vec::new()) };
}

/// Runs `f` with L3 off for every engine on this thread: each resolver ignores its voter's
/// stalled-view reports, so no stalled-view ask is made. L3 is on again when `f` returns or
/// unwinds.
pub fn with_l3_off<R>(f: impl FnOnce() -> R) -> R {
    struct Restore;
    impl Drop for Restore {
        fn drop(&mut self) {
            L3_OFF.with(|off| off.set(false));
        }
    }
    L3_OFF.with(|off| off.set(true));
    let _restore = Restore;
    f()
}

/// Logs a stalled-view report as the resolver receives it, and says whether L3 is off, in
/// which case the resolver ignores the report.
pub(crate) fn stalled(stall: Stall) -> bool {
    STALLS.with(|log| log.borrow_mut().push(stall));
    L3_OFF.with(Cell::get)
}

/// Every stalled-view report on this thread since the last call, in order.
pub fn take_stalls() -> Vec<Stall> {
    STALLS.with(|log| std::mem::take(&mut *log.borrow_mut()))
}

/// Records a certificate counted for a stalled ask (Patch 3's `count_recovery`).
pub(crate) fn record_recovery(recovery: Recovery) {
    RECOVERIES.with(|log| log.borrow_mut().push(recovery));
}

/// Every certificate counted for a stalled ask on this thread since the last call, in order.
pub fn take_recoveries() -> Vec<Recovery> {
    RECOVERIES.with(|log| std::mem::take(&mut *log.borrow_mut()))
}
