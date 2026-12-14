//! Network D2's descriptor check.

use super::*;

#[test]
fn nofile_raised_or_refused() {
    // Below the minimum: refused, naming the limit.
    assert_eq!(target(1_024, None), Err(Refused::TooLow { hard: 1_024 }));
    assert_eq!(target(NOFILE_MIN, None), Ok(NOFILE_MIN));
    assert_eq!(target(524_288, None), Ok(524_288));
    // macOS: never above OPEN_MAX, an unlimited hard limit included.
    assert_eq!(target(u64::MAX, Some(MACOS_OPEN_MAX)), Ok(MACOS_OPEN_MAX));
    assert_eq!(target(8_192, Some(MACOS_OPEN_MAX)), Ok(8_192));
    assert_eq!(
        target(2_048, Some(MACOS_OPEN_MAX)),
        Err(Refused::TooLow { hard: 2_048 })
    );
    // On the development host the soft limit becomes the hard one (or the platform's cap).
    #[cfg(unix)]
    {
        let raised = raise_nofile().unwrap();
        let mut limit = libc::rlimit {
            rlim_cur: 0,
            rlim_max: 0,
        };
        // SAFETY: as in `raise_nofile`.
        assert_eq!(
            unsafe { libc::getrlimit(libc::RLIMIT_NOFILE, &raw mut limit) },
            0
        );
        assert_eq!(limit.rlim_cur, raised);
        assert!(raised >= NOFILE_MIN);
    }
}
