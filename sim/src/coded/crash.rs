//! Crash points on a member's signer record (M1 PR 6g; signer spec P1, the record's flush
//! points). The record's only partition is `signer` (`kestrel_signer::PARTITION`), and each of
//! its writes (K1 step 6, K3, K5, K6) is two `Metadata` syncs. A sync reaches storage as one
//! durable operation on one of CW's two copies: a write with `WriteOptions::SYNC`, or a blob
//! `sync` after an unsynced write and resize (CW `storage/src/metadata/storage.rs`
//! `write_next_version`). The member's namespace (`ns.rs`) sees every such operation, so the
//! points live there and the signer crate has no test hook.
//!
//! The count is of storage barriers, not of `Metadata::sync` calls: a sync that changes nothing
//! writes nothing (`write_next_version`), and CW's open adds one when it repairs a damaged copy
//! (`normalize`). Every armed fixture starts from two valid copies, so each record sync is one
//! barrier.
//!
//! Armed at the n-th durable operation from now, the member halts there for good: before it
//! (nothing of it reaches storage), or after it returns. The halt keeps what was in flight
//! (the copy's unsynced writes and the operation's own), so a test can build what a power cut
//! leaves: the durable image, plus the write in flight lost, torn or complete.

use std::collections::BTreeMap;
use std::sync::Arc;

use commonware_utils::sync::Mutex;

/// Where the member halts, around a durable operation.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum At {
    Before,
    After,
}

/// One write to a copy since its last durable operation.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Write {
    At(u64, Vec<u8>),
    Resize(u64),
}

/// A halt: the copy, where, and the writes a completed operation makes durable.
#[derive(Clone, Debug)]
pub struct Halt {
    pub at: At,
    pub copy: Vec<u8>,
    pub writes: Vec<Write>,
}

/// A member's crash point, kept across restarts.
#[derive(Clone, Default)]
pub struct Crash(Arc<Mutex<Armed>>);

#[derive(Default)]
struct Armed {
    /// Where to halt, and how many durable operations to let through first.
    point: Option<(At, usize)>,
    halted: Option<Halt>,
    /// Per copy, its writes since its last durable operation.
    pending: BTreeMap<Vec<u8>, Vec<Write>>,
}

impl Crash {
    /// Halts at the `nth` durable operation on the record from now (1 is the next one).
    pub fn arm(&self, at: At, nth: usize) {
        assert!(nth >= 1);
        let mut armed = self.0.lock();
        armed.point = Some((at, nth - 1));
        armed.halted = None;
    }

    /// The halt, once the member reached its point.
    pub fn halted(&self) -> Option<Halt> {
        self.0.lock().halted.clone()
    }

    /// Notes an unsynced write or resize to `copy`.
    pub(crate) fn wrote(&self, copy: &[u8], write: Write) {
        self.0
            .lock()
            .pending
            .entry(copy.to_vec())
            .or_default()
            .push(write);
    }

    /// A durable operation on `copy`, whose own write (if any) is `write`: where to halt, if
    /// here. Clears the copy's pending writes, which the operation makes durable.
    pub(crate) fn durable(&self, copy: &[u8], write: Option<Write>) -> Option<At> {
        let mut armed = self.0.lock();
        let mut writes = armed.pending.remove(copy).unwrap_or_default();
        writes.extend(write);
        let (at, skip) = armed.point?;
        if skip > 0 {
            armed.point = Some((at, skip - 1));
            return None;
        }
        armed.point = None;
        armed.halted = Some(Halt {
            at,
            copy: copy.to_vec(),
            writes,
        });
        Some(at)
    }
}

/// `old` with `writes` applied, as storage holds it once they are durable.
pub fn applied(old: &[u8], writes: &[Write]) -> Vec<u8> {
    let mut out = old.to_vec();
    for write in writes {
        match write {
            Write::At(offset, bytes) => {
                let offset = usize::try_from(*offset).expect("an offset");
                if out.len() < offset + bytes.len() {
                    out.resize(offset + bytes.len(), 0);
                }
                out[offset..offset + bytes.len()].copy_from_slice(bytes);
            }
            Write::Resize(len) => out.resize(usize::try_from(*len).expect("a length"), 0),
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn halts_at_the_nth_and_keeps_what_was_in_flight() {
        let crash = Crash::default();
        crash.arm(At::Before, 2);
        crash.wrote(b"left", Write::At(0, vec![1, 2]));
        assert_eq!(crash.durable(b"left", None), None);
        assert!(crash.halted().is_none());
        crash.wrote(b"right", Write::At(0, vec![3]));
        crash.wrote(b"right", Write::Resize(1));
        assert_eq!(
            crash.durable(b"right", Some(Write::At(1, vec![4]))),
            Some(At::Before)
        );
        let halt = crash.halted().unwrap();
        assert_eq!(halt.copy, b"right");
        assert_eq!(
            halt.writes,
            vec![
                Write::At(0, vec![3]),
                Write::Resize(1),
                Write::At(1, vec![4])
            ]
        );
        assert_eq!(applied(&[9, 9, 9], &halt.writes), vec![3, 4]);
        // Disarmed: the next operation goes through.
        assert_eq!(crash.durable(b"left", None), None);
    }
}
