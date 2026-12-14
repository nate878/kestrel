# 0050: certifying a notarized block skips BV2 (Patch 8)

Date: 2026-12-14
Status: accepted (owner, 2026-12-14: BV2's clock window applies only to a fresh proposal; Patch 8 approved if small, passing only CW's existing fresh-vs-certify distinction, and upstreamable)

## Context
- **The hang** (`docs/research/slow-rejoin-findings.md`, confirmed by run): in `m1_stall_restart_leaves_its_view` without the fix, member 6, restarted 20 s into a finality stall, replays to view 91. Certifying it calls `App::verify` on the block at height 91, then 11.3 s old. BV2 keeps it pending forever, and the member votes in no later view until the stall ends.
- **CW already tells the two apart** but does not say which to the application. Coded marshal's `deferred_verify` takes `Stage::Verified` for a fresh proposal (`marshal/coding/marshaled.rs:1012`) and `Stage::Certified` when it certifies without a gate to reuse (`certify_from_embedded_context`, `marshaled.rs:597-601`). Both call `Application::verify` (`marshaled.rs:471`). Nothing else reaches the application, so a Kestrel wrapper could tell them apart only by tracking state of its own.
- **No upstream equivalent** on CW main `2e8d90c01`, nor an issue or PR.

## Decision
- **Patch 8:** `Application` gains `verify_notarized`, whose default calls `verify`; coded marshal's `Stage::Certified` path calls it. That is about 20 lines of code, plus a test and two adapted upstream test expectations. Upstream draft: `docs/research/cw-verify-notarized-issue.md`.
- **Kestrel's `App`** implements it as `verify` without BV2's window, at entry and before answering. AP4's pause, AP5's walk and gap, and every certification check still apply.
- **Measured** (`m1_stall_restart_leaves_its_view`, seed `0xb2`): the member certifies view 91 5.2 s after its restart, live, executing in its store; the block is 15.3 s old. It votes in view 92 at 6.2 s. That time is AP5's rebuild of 31 blocks at 112 ms each, plus the fetches. Without Patch 8 the run fails.

## Alternatives considered
- **A Kestrel wrapper:** CW passes no distinction, so it would have to track notarizations itself.
- **Dropping BV2's lower bound:** BV2 still matters for a fresh proposal's application verification. That verification gates this node's certification and finalize vote through marshal's gate. It does not gate the coded notarize vote, which marshal releases once the node's own shard validates (consensus B1).

## Consequences
- **Rules:** BV2 now covers only `verify`; consensus N1 is added (a new CW diff, under F3).
- **Not fixed: the catch-up rate.** Out of a stall, the restarted member moves one view per L3 cycle, about 1.3 s: the 1 s leader timeout, the ask, then certification. The others moved at about 2.2 views a second. In 30 s it went from view 91 to 109 while member 0 went from 114 to 180, so it does not catch up until the stall ends. Each view it enters is one whose leader's vote it never saw (decision 0049's trap). Option 2 of the findings, an ask right after a view entered through an L3 reply, addresses this; that is a Patch 3 change, for the owner.
- **Not fixed: a gate held by a fresh verification.** A certification that claims a gate reuses the fresh `verify` already running. If that call is pending on BV2, `before_answering` keeps it pending, and so does the certification. That happens when the block arrived over 10 s old, or when its AP5 walk outlasts the window. The failure table records this. For the owner: BV2 could judge a fresh proposal once, on entry, deleting the recheck.
