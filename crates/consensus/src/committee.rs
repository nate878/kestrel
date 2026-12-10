//! Committees: the record checks every verifier needs (wallet-trust E3), consensus admission (W1)
//! and the weighted quorum (W2).

use core::fmt;

use crate::key::ValidatorKey;

/// The most members a committee record may hold (wallet-trust E3).
pub const MAX_RECORD_MEMBERS: usize = 128;
/// The admitted committee sizes are n = 3f + 1 within these bounds (W1).
pub const MIN_ADMITTED: usize = 4;
pub const MAX_ADMITTED: usize = 127;

/// One member of a committee record: its key and its frozen integer weight.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Member {
    pub key: ValidatorKey,
    pub weight: u64,
}

/// Why a committee was refused. Each variant names the failed check.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CommitteeError {
    /// The record holds no members or more than 128 (E3).
    RecordSize { n: usize },
    /// The key at `index` equals the one before it (E3).
    DuplicateKey { index: usize },
    /// The key at `index` sorts below the one before it (E3).
    NotAscending { index: usize },
    /// The member at `index` has weight 0 (E3).
    ZeroWeight { index: usize },
    /// The total weight does not fit in a u64 (E3).
    WeightOverflow,
    /// n is outside 4 ..= 127 (W1).
    AdmissionSize { n: usize },
    /// n is not 3f + 1 (W1).
    NotThreeFPlusOne { n: usize },
    /// 3 × (the f heaviest weights) is not below W (W1).
    Cap { top_f: u128, total: u64 },
}

impl CommitteeError {
    /// A short, stable name for the failed check, used in the published vectors.
    pub fn kind(&self) -> &'static str {
        match self {
            Self::RecordSize { .. } => "record size",
            Self::DuplicateKey { .. } => "duplicate key",
            Self::NotAscending { .. } => "keys not ascending",
            Self::ZeroWeight { .. } => "zero weight",
            Self::WeightOverflow => "weight overflow",
            Self::AdmissionSize { .. } => "admission size",
            Self::NotThreeFPlusOne { .. } => "n not 3f+1",
            Self::Cap { .. } => "voting-power cap",
        }
    }
}

impl fmt::Display for CommitteeError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::RecordSize { n } => write!(f, "committee record has {n} members, not 1 to 128"),
            Self::DuplicateKey { index } => write!(f, "committee key {index} is a duplicate"),
            Self::NotAscending { index } => write!(f, "committee key {index} is not ascending"),
            Self::ZeroWeight { index } => write!(f, "committee member {index} has weight 0"),
            Self::WeightOverflow => write!(f, "committee weight does not fit in a u64"),
            Self::AdmissionSize { n } => write!(f, "committee of {n} is outside 4 to 127"),
            Self::NotThreeFPlusOne { n } => write!(f, "committee of {n} is not 3f + 1"),
            Self::Cap { top_f, total } => write!(
                f,
                "voting-power cap: 3 x {top_f} (the f heaviest) is not below the total {total}"
            ),
        }
    }
}

impl std::error::Error for CommitteeError {}

/// W2: Q = ⌊2W/3⌋ + 1, computed in u128.
pub fn quorum(total: u64) -> u128 {
    2 * u128::from(total) / 3 + 1
}

/// A committee record that passes the wallet-trust spec's E3: 1 to 128 members, strictly
/// ascending keys, weights ≥ 1, W fits a u64. This is all a `CommitteeVerifier` needs (V1).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Committee {
    members: Vec<Member>,
    total: u64,
}

impl Committee {
    pub fn new(members: Vec<Member>) -> Result<Self, CommitteeError> {
        let n = members.len();
        if n == 0 || n > MAX_RECORD_MEMBERS {
            return Err(CommitteeError::RecordSize { n });
        }
        for (index, pair) in members.windows(2).enumerate() {
            match pair[0].key.cmp(&pair[1].key) {
                core::cmp::Ordering::Less => {}
                core::cmp::Ordering::Equal => {
                    return Err(CommitteeError::DuplicateKey { index: index + 1 });
                }
                core::cmp::Ordering::Greater => {
                    return Err(CommitteeError::NotAscending { index: index + 1 });
                }
            }
        }
        if let Some(index) = members.iter().position(|m| m.weight == 0) {
            return Err(CommitteeError::ZeroWeight { index });
        }
        let total: u128 = members.iter().map(|m| u128::from(m.weight)).sum();
        let total = u64::try_from(total).map_err(|_| CommitteeError::WeightOverflow)?;
        Ok(Self { members, total })
    }

    pub fn members(&self) -> &[Member] {
        &self.members
    }

    /// W, the total weight.
    pub fn total(&self) -> u64 {
        self.total
    }

    /// Q (W2).
    pub fn quorum(&self) -> u128 {
        quorum(self.total)
    }
}

/// A committee admitted for consensus under W1. Only this builds a consensus `Scheme`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AdmittedCommittee(Committee);

impl AdmittedCommittee {
    /// W1: E3, then n = 3f + 1 with 4 ≤ n ≤ 127, then the voting-power cap 3 × top-f < W.
    pub fn admit(members: Vec<Member>) -> Result<Self, CommitteeError> {
        let committee = Committee::new(members)?;
        let weights: Vec<u64> = committee.members.iter().map(|m| m.weight).collect();
        check_shape(&weights)?;
        Ok(Self(committee))
    }

    pub fn committee(&self) -> &Committee {
        &self.0
    }

    /// f, where n = 3f + 1.
    pub fn max_faults(&self) -> usize {
        (self.0.members.len() - 1) / 3
    }
}

/// W1's size and cap checks over the weights of an E3-valid record. Every sum and product is
/// in u128.
pub(crate) fn check_shape(weights: &[u64]) -> Result<(), CommitteeError> {
    let n = weights.len();
    if !(MIN_ADMITTED..=MAX_ADMITTED).contains(&n) {
        return Err(CommitteeError::AdmissionSize { n });
    }
    if n % 3 != 1 {
        return Err(CommitteeError::NotThreeFPlusOne { n });
    }
    let f = (n - 1) / 3;
    let mut sorted = weights.to_vec();
    sorted.sort_unstable_by(|a, b| b.cmp(a));
    let top_f: u128 = sorted.iter().take(f).map(|&w| u128::from(w)).sum();
    let total: u128 = weights.iter().map(|&w| u128::from(w)).sum();
    if 3 * top_f >= total {
        return Err(CommitteeError::Cap {
            top_f,
            total: u64::try_from(total).map_err(|_| CommitteeError::WeightOverflow)?,
        });
    }
    Ok(())
}
