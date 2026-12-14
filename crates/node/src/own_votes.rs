//! K3's source: the node's own votes, seen where they cannot be dropped (decision 0041, D-1, as
//! corrected by decision 0043).
//!
//! - `OwnVotes` wraps the vote channel's sender. Only the voter holds that sender, and it sends
//!   only its own votes, after its journal sync. CW's `Sender::send` is a blanket method over
//!   `LimitedSender`, so the wrapper is a `LimitedSender` whose `check` always succeeds. Its
//!   checked sender raises the cell from the vote's epoch, then forwards the same bytes to the
//!   inner checked sender, or reports not accepted when the inner check refused every peer.
//! - `OwnReported` wraps the reporter: at restart the voter reports its replayed own votes there.
//! - `EpochCell` keeps only the highest epoch, so it never overflows. Raises coalesce: the record
//!   writes the highest epoch, which is all K3 needs. Raising takes the cell's lock only to compare
//!   and store one value, as the record's task does to read it; no I/O or await runs under it.

use std::marker::PhantomData;
use std::sync::Arc;
use std::time::SystemTime;

use commonware_actor::{Feedback, Unreliable};
use commonware_codec::DecodeExt as _;
use commonware_consensus::simplex::types::{Activity, Attributable as _, Vote};
use commonware_consensus::types::Participant;
use commonware_consensus::{Epochable as _, Reporter};
use commonware_cryptography::Digest;
use commonware_p2p::{CheckedSender, LimitedSender, Recipients};
use commonware_runtime::IoBufs;
use commonware_utils::channel::watch;
use kestrel_consensus::scheme::Scheme;

/// The highest epoch of an own vote the node has released or replayed.
#[derive(Clone, Debug)]
pub struct EpochCell(Arc<watch::Sender<Option<u64>>>);

impl Default for EpochCell {
    fn default() -> Self {
        Self(Arc::new(watch::channel(None).0))
    }
}

impl EpochCell {
    /// Raises the cell to `epoch` if it is higher. Never blocks.
    pub fn raise(&self, epoch: u64) {
        self.0.send_if_modified(|held| {
            let higher = held.is_none_or(|held| epoch > held);
            if higher {
                *held = Some(epoch);
            }
            higher
        });
    }

    /// The highest epoch raised so far.
    pub fn get(&self) -> Option<u64> {
        *self.0.borrow()
    }

    /// Wakes on each raise; the record's task follows it.
    pub fn subscribe(&self) -> watch::Receiver<Option<u64>> {
        self.0.subscribe()
    }
}

/// The vote channel's sender, seen by K3. `D` is the votes' payload digest.
#[derive(Clone, Debug)]
pub struct OwnVotes<S, D> {
    inner: S,
    cell: EpochCell,
    digest: PhantomData<fn() -> D>,
}

impl<S, D> OwnVotes<S, D> {
    pub const fn new(inner: S, cell: EpochCell) -> Self {
        Self {
            inner,
            cell,
            digest: PhantomData,
        }
    }

    #[cfg(test)]
    pub(crate) const fn inner(&self) -> &S {
        &self.inner
    }
}

/// `OwnVotes`'s checked sender: the inner one, or none when the inner check refused every peer.
pub struct OwnChecked<'a, S: LimitedSender + 'a, D> {
    inner: Option<S::Checked<'a>>,
    cell: EpochCell,
    digest: PhantomData<fn() -> D>,
}

impl<S: LimitedSender, D: Digest> LimitedSender for OwnVotes<S, D> {
    type PublicKey = S::PublicKey;
    type Checked<'a>
        = OwnChecked<'a, S, D>
    where
        Self: 'a;

    /// Always succeeds, so the vote reaches `send` even when every peer is rate-limited. The
    /// voter only calls `Sender::send`, which then returns what the inner sender's would.
    fn check(
        &mut self,
        recipients: Recipients<Self::PublicKey>,
    ) -> Result<Self::Checked<'_>, SystemTime> {
        Ok(OwnChecked {
            inner: self.inner.check(recipients).ok(),
            cell: self.cell.clone(),
            digest: PhantomData,
        })
    }
}

impl<S: LimitedSender, D: Digest> CheckedSender for OwnChecked<'_, S, D> {
    type PublicKey = S::PublicKey;

    fn recipients(&self) -> Vec<Self::PublicKey> {
        self.inner
            .as_ref()
            .map_or_else(Vec::new, CheckedSender::recipients)
    }

    fn send(self, message: impl Into<IoBufs> + Send, priority: bool) -> Unreliable<Feedback> {
        let message = message.into().coalesce();
        // Only the voter sends here, and only its own votes: anything that does not decode as
        // one is forwarded untouched.
        if let Ok(vote) = Vote::<Scheme, D>::decode(message.clone()) {
            self.cell.raise(vote.epoch().get());
        }
        match self.inner {
            Some(inner) => inner.send(message, priority),
            None => Unreliable::rejected(),
        }
    }
}

/// The reporter, seen by K3: raises the cell for the node's own replayed votes.
#[derive(Clone, Debug)]
pub struct OwnReported<R> {
    inner: R,
    me: Participant,
    cell: EpochCell,
}

impl<R> OwnReported<R> {
    pub const fn new(inner: R, me: Participant, cell: EpochCell) -> Self {
        Self { inner, me, cell }
    }
}

impl<R, D> Reporter for OwnReported<R>
where
    R: Reporter<Activity = Activity<Scheme, D>>,
    D: Digest,
{
    type Activity = Activity<Scheme, D>;

    fn report(&mut self, activity: Self::Activity) -> Feedback {
        let signer = match &activity {
            Activity::Notarize(vote) => Some((vote.signer(), vote.epoch())),
            Activity::Nullify(vote) => Some((vote.signer(), vote.epoch())),
            Activity::Finalize(vote) => Some((vote.signer(), vote.epoch())),
            _ => None,
        };
        if let Some((signer, epoch)) = signer
            && signer == self.me
        {
            self.cell.raise(epoch.get());
        }
        self.inner.report(activity)
    }
}
