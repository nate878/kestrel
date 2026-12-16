//! The per-command budget (wallet-trust B2) and P1's rule: each node is tried at most once.

/// B2's testnet defaults.
pub const BYTES_MAX: u64 = 4 * 1024 * 1024;
pub const COMPOSITE_MAX: u64 = 10_000;
pub const NODES_MAX: usize = 8;
pub const REQUEST_MS: u64 = 10_000;
pub const COMMAND_MS: u64 = 60_000;

/// Which budget ran out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Exceeded {
    Bytes,
    Verifications,
    Time,
}

impl std::fmt::Display for Exceeded {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let what = match self {
            Self::Bytes => "bytes",
            Self::Verifications => "verifications",
            Self::Time => "time",
        };
        write!(
            f,
            "Stopped: verification budget exceeded ({what}); nothing shown as verified."
        )
    }
}

/// One command's budget. Times are milliseconds on the caller's monotonic clock.
#[derive(Clone, Debug)]
pub struct Budget {
    bytes: u64,
    composite: u64,
    deadline_ms: u64,
}

impl Budget {
    pub fn new(start_ms: u64) -> Self {
        Self {
            bytes: 0,
            composite: 0,
            deadline_ms: start_ms.saturating_add(COMMAND_MS),
        }
    }

    /// Charges bytes received and composite verifications, refusing past either limit. Charge
    /// before reading or verifying, so a limit holds before the work it bounds.
    pub fn charge(&mut self, bytes: u64, composite: u64) -> Result<(), Exceeded> {
        let bytes = self.bytes.saturating_add(bytes);
        let composite = self.composite.saturating_add(composite);
        if bytes > BYTES_MAX {
            return Err(Exceeded::Bytes);
        }
        if composite > COMPOSITE_MAX {
            return Err(Exceeded::Verifications);
        }
        (self.bytes, self.composite) = (bytes, composite);
        Ok(())
    }

    /// How long the next request may wait: at most 10 s, and never past the command's 60 s.
    pub fn request_timeout(&self, now_ms: u64) -> Result<u64, Exceeded> {
        let left = self
            .deadline_ms
            .checked_sub(now_ms)
            .filter(|&l| l > 0)
            .ok_or(Exceeded::Time)?;
        Ok(left.min(REQUEST_MS))
    }
}

/// How one node's attempt ended.
pub enum Attempt<T, F> {
    Verified(T),
    /// The node sent data that failed verification, or did not answer: the next is tried.
    Failed(F),
}

/// P1: tries `nodes` in order, each distinct node at most once and at most [`NODES_MAX`] of them, until one
/// gives verified data. A budget that runs out stops at once. Otherwise every node's failure is
/// returned, in order, for P1's screen.
pub fn first_verified<N: PartialEq + Clone, T, F>(
    nodes: impl IntoIterator<Item = N>,
    mut attempt: impl FnMut(N) -> Result<Attempt<T, F>, Exceeded>,
) -> Result<Result<T, Vec<F>>, Exceeded> {
    let mut failures = Vec::new();
    let mut distinct: Vec<N> = Vec::new();
    for node in nodes {
        if distinct.len() == NODES_MAX {
            break;
        }
        if !distinct.contains(&node) {
            distinct.push(node);
        }
    }
    for node in distinct {
        match attempt(node)? {
            Attempt::Verified(value) => return Ok(Ok(value)),
            Attempt::Failed(why) => failures.push(why),
        }
    }
    Ok(Err(failures))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn budget_bytes_exceeded() {
        let mut b = Budget::new(0);
        b.charge(BYTES_MAX, 0).unwrap();
        assert_eq!(b.charge(1, 0), Err(Exceeded::Bytes));
        assert_eq!(
            Exceeded::Bytes.to_string(),
            "Stopped: verification budget exceeded (bytes); nothing shown as verified."
        );
    }

    #[test]
    fn budget_verifications_exceeded() {
        let mut b = Budget::new(0);
        b.charge(0, COMPOSITE_MAX).unwrap();
        assert_eq!(b.charge(0, 1), Err(Exceeded::Verifications));
    }

    #[test]
    fn budget_time_exceeded() {
        let b = Budget::new(1_000);
        assert_eq!(b.request_timeout(1_000), Ok(REQUEST_MS));
        assert_eq!(b.request_timeout(55_000), Ok(6_000));
        assert_eq!(b.request_timeout(61_000), Err(Exceeded::Time));
    }

    /// P1: a node that fails verification is skipped, the next is tried, and none twice.
    #[test]
    fn bad_node_skipped() {
        let mut tried = Vec::new();
        let got = first_verified(0..20, |n| {
            tried.push(n);
            Ok(if n == 2 {
                Attempt::Verified(n)
            } else {
                Attempt::Failed(n)
            })
        });
        assert_eq!(got, Ok(Ok(2)));
        assert_eq!(tried, vec![0, 1, 2]);
        let mut tried = 0;
        let got: Result<Result<(), Vec<u32>>, _> = first_verified(0..20, |n| {
            tried += 1;
            Ok(Attempt::Failed(n))
        });
        assert_eq!(got, Ok(Err((0..8).collect())));
        assert_eq!(tried, NODES_MAX);
        // A node listed twice is tried once.
        let mut tried = Vec::new();
        let _: Result<Result<(), Vec<u32>>, _> = first_verified([3, 3, 4, 3], |n| {
            tried.push(n);
            Ok(Attempt::Failed(n))
        });
        assert_eq!(tried, vec![3, 4]);
        let got: Result<Result<(), Vec<u32>>, _> = first_verified(0..20, |_| Err(Exceeded::Time));
        assert_eq!(got, Err(Exceeded::Time));
    }
}
