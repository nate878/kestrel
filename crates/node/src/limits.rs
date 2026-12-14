//! The descriptor limit at start (network D2; STATUS F4; decision 0041, D-4). The node raises
//! its soft `RLIMIT_NOFILE` to the hard limit and refuses to start when the hard limit is below
//! `NOFILE_MIN`. On macOS the soft limit is capped at `OPEN_MAX`, since `setrlimit` refuses
//! more there, `RLIM_INFINITY` included (macOS `setrlimit(2)`, COMPATIBILITY).

use core::fmt;

/// The fewest descriptors a node runs with: well above its need at full retention, about 1,000
/// (decision 0041, D-4).
pub const NOFILE_MIN: u64 = 4_096;

/// macOS's per-process maximum for the soft limit (`<sys/syslimits.h>`, `OPEN_MAX`).
pub const MACOS_OPEN_MAX: u64 = 10_240;

/// Why the node does not start.
#[derive(Debug, PartialEq, Eq)]
pub enum Refused {
    /// The hard limit, capped as the platform requires, is below `NOFILE_MIN`.
    TooLow { hard: u64 },
    /// `getrlimit` or `setrlimit` failed.
    Os(String),
}

impl fmt::Display for Refused {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::TooLow { hard } => write!(
                f,
                "the open-file limit is {hard}; the node needs at least {NOFILE_MIN} \
                 (raise the hard limit, e.g. `ulimit -Hn` or the service's LimitNOFILE)"
            ),
            Self::Os(e) => write!(f, "cannot read or raise the open-file limit: {e}"),
        }
    }
}

impl std::error::Error for Refused {}

/// The soft limit to set for a hard limit of `hard`, under the platform's cap if it has one.
pub fn target(hard: u64, cap: Option<u64>) -> Result<u64, Refused> {
    let target = cap.map_or(hard, |cap| hard.min(cap));
    if target < NOFILE_MIN {
        return Err(Refused::TooLow { hard: target });
    }
    Ok(target)
}

/// The platform's cap on the soft limit.
const fn cap() -> Option<u64> {
    if cfg!(target_os = "macos") {
        Some(MACOS_OPEN_MAX)
    } else {
        None
    }
}

/// Raises the soft limit and returns it. The node calls it first (PR 9's binary).
#[cfg(unix)]
pub fn raise_nofile() -> Result<u64, Refused> {
    let mut limit = libc::rlimit {
        rlim_cur: 0,
        rlim_max: 0,
    };
    // SAFETY: `getrlimit` writes one `rlimit` through a valid, exclusive pointer.
    if unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) } != 0 {
        return Err(Refused::Os(std::io::Error::last_os_error().to_string()));
    }
    let target = target(limit.rlim_max, cap())?;
    if limit.rlim_cur < target {
        limit.rlim_cur = target;
        // SAFETY: `setrlimit` reads one `rlimit` through a valid pointer.
        if unsafe { libc::setrlimit(libc::RLIMIT_NOFILE, &raw const limit) } != 0 {
            return Err(Refused::Os(std::io::Error::last_os_error().to_string()));
        }
    }
    Ok(target.max(limit.rlim_cur))
}

#[cfg(test)]
#[path = "limits_tests.rs"]
mod tests;
