//! The reporter each node's engine reports to: CW's mock reporter, behind a tap that shows the
//! ledger every activity first. CW's voter reports each own vote it replays, and its batcher
//! reports each vote it accepts, own votes included, so the tap sees own votes at both places
//! a vote leaves the voter without the network (`ledger.rs`).

use commonware_actor::Feedback;
use commonware_consensus::simplex::elector;
use commonware_consensus::simplex::types::Activity;
use kestrel_consensus::scheme::Scheme;

use crate::ledger::{D, Ledger};
use crate::node::Reporter;

#[derive(Clone)]
pub struct Observed<L: elector::Config<Scheme>> {
    pub inner: Reporter<L>,
    pub ledger: Ledger,
    /// The node's ID in the ledger.
    pub node: usize,
    /// The node's signer index.
    pub me: u32,
}

impl<L: elector::Config<Scheme>> commonware_consensus::Reporter for Observed<L> {
    type Activity = Activity<Scheme, D>;

    fn report(&mut self, activity: Self::Activity) -> Feedback {
        self.ledger.observe(self.node, self.me, &activity);
        self.inner.report(activity)
    }
}
