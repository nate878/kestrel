//! BP1: the proposal's time.

use super::propose::timestamp;
use commonware_runtime::{Clock as _, Runner as _, deterministic};
use std::time::{Duration, UNIX_EPOCH};

fn now_ms(ctx: &deterministic::Context) -> u64 {
    ctx.current()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_millis() as u64
}

/// A parent ahead of the clock is waited for until its time plus 50 ms; one behind gives the
/// clock's time at once; a parent time with no valid child gives none.
#[test]
fn proposal_timestamp() {
    deterministic::Runner::default().start(|ctx| async move {
        ctx.sleep(Duration::from_secs(60)).await;
        let start = now_ms(&ctx);

        let ahead = start + 30_000;
        assert_eq!(timestamp(&ctx, ahead).await, Some(ahead + 50));
        assert!(now_ms(&ctx) >= ahead + 50);

        let now = now_ms(&ctx);
        assert_eq!(timestamp(&ctx, now - 10_000).await, Some(now));
        assert_eq!(now_ms(&ctx), now);

        assert_eq!(timestamp(&ctx, u64::MAX - 10).await, None);
    });
}
