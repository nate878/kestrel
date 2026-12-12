//! The ledger's records for S5's power-loss scenarios (signer spec P1, P2): when each node first
//! sent in each view while a run's clock is set, the block a node halted while storing, its
//! synced blocks reset to what survived a loss, and the votes each signer sent.

use std::collections::{BTreeMap, BTreeSet};
use std::time::SystemTime;

use commonware_consensus::types::View;
use commonware_cryptography::Digest;

use super::{Ledger, Sent};

impl<P: Digest> Ledger<P> {
    /// Times every later send by `clock`, the current run's; `None` stops timing, so the ledger
    /// can be carried into another run.
    pub fn set_clock(&self, clock: Option<Box<dyn Fn() -> SystemTime + Send>>) {
        self.0.lock().clock = clock;
    }

    /// When `node` first sent a vote in a view past `view`, while the clock was set.
    pub fn first_sent_after(&self, node: usize, view: View) -> Option<SystemTime> {
        let inner = self.0.lock();
        inner
            .first_sent
            .iter()
            .filter(|((i, v), _)| *i == node && *v > view)
            .map(|(_, t)| *t)
            .min()
    }

    /// Records that `node` halted at the block store's crash `point` while storing `payload`.
    pub fn halted_block(&self, node: usize, point: &'static str, payload: P) {
        self.0.lock().halted_block = Some((node, point, payload));
    }

    /// The block store crash point a node halted at since the last call, with its block.
    pub fn take_halted_block(&self) -> Option<(usize, &'static str, P)> {
        self.0.lock().halted_block.take()
    }

    /// Replaces the blocks `node` holds synced with `durable`, read from its storage after a
    /// power loss, so B3 judges its later finalizes against what survived.
    pub fn replace_synced(&self, node: usize, durable: BTreeSet<P>) {
        self.0.lock().synced.insert(node, durable);
    }

    /// Every vote `signer` released, by view: the proposals it notarized and finalized, by
    /// encoding, and whether it nullified.
    pub fn sent_by(&self, signer: u32) -> BTreeMap<View, Sent> {
        let inner = self.0.lock();
        inner
            .slots
            .iter()
            .filter(|((s, _, _), _)| *s == signer)
            .map(|((_, _, view), slot)| {
                let sent = (slot.notarize.clone(), slot.finalize.clone(), slot.nullify);
                (*view, sent)
            })
            .collect()
    }
}
