//! The taps through which the ledger sees each node (`ledger.rs`):
//! - `Observed`, the reporter each engine reports to: CW's mock reporter, behind a tap that
//!   shows the ledger every activity first. CW's voter reports each own vote it replays, and its
//!   batcher reports each vote it accepts, own votes included;
//! - `Watched`, the node's vote sender: each vote is judged inside `send`, as the voter calls
//!   it, before the network's rate limit can drop it.

use std::time::SystemTime;

use commonware_actor::{Feedback, Unreliable};
use commonware_consensus::simplex::elector;
use commonware_consensus::simplex::types::Activity;
use commonware_cryptography::Digest;
use commonware_p2p::{CheckedSender, LimitedSender, Recipients};
use commonware_runtime::IoBufs;
use kestrel_consensus::scheme::Scheme;

use crate::ledger::{D, Ledger};
use crate::node::Reporter;

#[derive(Clone)]
pub struct Observed<L: elector::Config<Scheme>, P: Digest = D> {
    pub inner: Reporter<L, P>,
    pub ledger: Ledger<P>,
    /// The node's ID in the ledger.
    pub node: usize,
    /// The node's signer index.
    pub me: u32,
}

impl<L: elector::Config<Scheme>, P: Digest> commonware_consensus::Reporter for Observed<L, P> {
    type Activity = Activity<Scheme, P>;

    fn report(&mut self, activity: Self::Activity) -> Feedback {
        self.ledger.observe(self.node, self.me, &activity);
        self.inner.report(activity)
    }
}

/// A node's vote sender. CW's voter sends every own vote right after enqueuing it to its
/// batcher (`voter/actor.rs` `publish_vote`), through p2p's `Sender::send`, which is `check`
/// then `CheckedSender::send`. `check` here always succeeds, so the vote reaches `send` even
/// when every recipient is rate-limited, and is judged there: at enqueue. It is then passed to
/// the real sender, or not accepted if the real check refused every recipient, which is what
/// `Sender::send` returns in that case too.
#[derive(Clone)]
pub struct Watched<S, P: Digest = D> {
    pub inner: S,
    pub ledger: Ledger<P>,
    pub node: usize,
    /// False only in the self-tests that run a node unwatched.
    pub judged: bool,
}

pub struct WatchedChecked<'a, S: LimitedSender + 'a, P: Digest> {
    inner: Option<S::Checked<'a>>,
    ledger: Ledger<P>,
    node: usize,
    judged: bool,
}

impl<S: LimitedSender, P: Digest> LimitedSender for Watched<S, P> {
    type PublicKey = S::PublicKey;
    type Checked<'a>
        = WatchedChecked<'a, S, P>
    where
        Self: 'a;

    fn check(
        &mut self,
        recipients: Recipients<Self::PublicKey>,
    ) -> Result<Self::Checked<'_>, SystemTime> {
        // Unjudged (another channel, or a self-test), the sender is the inner one exactly.
        let inner = match self.inner.check(recipients) {
            Ok(checked) => Some(checked),
            Err(retry) if !self.judged => return Err(retry),
            Err(_) => None,
        };
        Ok(WatchedChecked {
            inner,
            ledger: self.ledger.clone(),
            node: self.node,
            judged: self.judged,
        })
    }
}

impl<S: LimitedSender, P: Digest> CheckedSender for WatchedChecked<'_, S, P> {
    type PublicKey = S::PublicKey;

    fn recipients(&self) -> Vec<Self::PublicKey> {
        self.inner
            .as_ref()
            .map(|c| c.recipients())
            .unwrap_or_default()
    }

    fn send(self, message: impl Into<IoBufs> + Send, priority: bool) -> Unreliable<Feedback> {
        let message = message.into().coalesce();
        if self.judged {
            self.ledger.release(self.node, message.clone());
        }
        match self.inner {
            Some(checked) => checked.send(message, priority),
            None => Unreliable::rejected(),
        }
    }
}

mod tests {
    use commonware_codec::Encode as _;
    use commonware_consensus::simplex::types::Vote;
    use commonware_consensus::types::View;
    use commonware_p2p::Sender as _;
    use commonware_p2p::utils::mocks::InertSender;
    use kestrel_consensus::key::ValidatorKey;

    use super::*;
    use crate::committee::Validators;
    use crate::forge;
    use crate::harness::EPOCH;

    /// A sender whose rate limit refuses every recipient.
    #[derive(Clone)]
    struct Refusing;

    impl LimitedSender for Refusing {
        type PublicKey = ValidatorKey;
        type Checked<'a> = <InertSender<ValidatorKey> as LimitedSender>::Checked<'a>;

        fn check(
            &mut self,
            _: Recipients<Self::PublicKey>,
        ) -> Result<Self::Checked<'_>, SystemTime> {
            Err(SystemTime::UNIX_EPOCH)
        }
    }

    /// B3 and D4 at enqueue: a vote the rate limit keeps off the network is still judged, and
    /// the send reports it as not sent, as an unwatched sender would.
    #[test]
    fn votes_are_judged_even_when_rate_limited() {
        let v = Validators::equal(4);
        let a = forge::proposal(EPOCH, 3, 2, b"A");
        let b = forge::proposal(EPOCH, 3, 2, b"B");
        let ledger = Ledger::<D>::default();
        let mut sender = Watched {
            inner: Refusing,
            ledger: ledger.clone(),
            node: 0,
            judged: true,
        };
        for p in [&a, &b] {
            let vote = Vote::<Scheme, D>::Finalize(forge::finalize(&v, 0, p));
            let sent = sender.send(Recipients::All, vote.encode(), true);
            assert!(sent.is_empty(), "the refused vote is reported as not sent");
        }
        assert_eq!(
            ledger.unsynced_finalizes(),
            vec![(0, View::new(3)), (0, View::new(3))],
            "B3 judged at enqueue"
        );
        assert_eq!(ledger.conflicts().len(), 1, "D4 judged at enqueue");
    }
}
