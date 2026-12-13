//! The pinned leader schedule (consensus O-C6, V9): CW's `RoundRobin` with rotating terms and no
//! seed, over the consensus scheme's participants, so block validity (execution BV1) names the
//! leader consensus elects.

use commonware_consensus::simplex::elector::RoundRobinElector;
use commonware_consensus::simplex::elector::{Config as _, Elector as _, RoundRobin};
use commonware_consensus::types::Round;
use commonware_cryptography::Sha256;
use commonware_utils::ordered::{Quorum as _, Set};

use crate::committee::Committee;
use crate::key::ValidatorKey;
use crate::scheme::Scheme;

/// The elector O-C6 pins.
pub fn pinned() -> RoundRobin<Sha256> {
    RoundRobin::default()
}

/// A committee's leader for each round.
pub struct Schedule {
    participants: Set<ValidatorKey>,
    elector: RoundRobinElector<Scheme>,
}

impl Schedule {
    /// The participants are ordered as the consensus scheme orders them.
    pub fn new(committee: &Committee) -> Self {
        let participants = Set::from_iter_dedup(committee.members().iter().map(|m| m.key.clone()));
        let elector = pinned().build(&participants);
        Self {
            participants,
            elector,
        }
    }

    /// The leader of `round`. The elector picks among the participants it was built with, so
    /// this is never `None`; a caller treats `None` as no leader.
    pub fn leader(&self, round: Round) -> Option<&ValidatorKey> {
        self.participants.key(self.elector.elect(round, ()))
    }
}
