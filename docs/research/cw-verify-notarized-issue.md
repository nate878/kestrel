# Upstream issue draft 7: certification cannot skip checks meant for fresh proposals

Not filed; for the owner. Kestrel carries the change as Patch 8 (consensus spec N1; decision 0050) and drops it when upstream merges an equivalent. No equivalent on CW main `2e8d90c01` (2026-12-14): `Application` there has `prepare`, `propose` and `verify` only (`consensus/src/lib.rs:546`), and an issue and PR search found none.

---

## Issue

**Title:** consensus/marshal: certification calls `Application::verify`, so an application cannot skip checks that only gate a vote on a fresh proposal

**Body:**

Version: v2026.11.0 (`2a4fd93`); the code is unchanged on main (`2e8d90c01`), under `simplex/marshal`.

**What happens.**
- Coded marshal verifies a block in two situations, and already tells them apart: `deferred_verify` takes `Stage::Verified` when Simplex asks it to verify a fresh proposal (`marshal/coding/marshaled.rs:1012`), and `Stage::Certified` when it certifies a notarized block without a gate to reuse (`certify_from_embedded_context`, `marshaled.rs:597-601`: after an unclean restart, or when a gate asks for recovery). Standard deferred marshal does the same (`standard/deferred.rs:439`, `782`).
- Both stages end in the same `Application::verify` call (`marshaled.rs:471`; `standard/validation.rs:232`), and the stage is not passed on.
- An application may reasonably refuse to verify a fresh proposal whose timestamp is far from its local clock, by staying pending, as `verify`'s documentation asks for an abstention. With coded marshal this does not withhold the notarize vote, which follows shard validation, but it does withhold the verdict that marshal's gate hands to certification. Once a quorum has notarized the block, the same check only stops this node from certifying it.
- **Seen in a 7-validator simulation:** during a finality stall, a validator restarted 20 s in replays its journal to a notarized view whose block is now over 10 s old. Certification goes through the embedded-context path, `verify` stays pending on the clock check, and the validator never leaves that view until finality resumes.

**Proposed fix:** a provided method on `Application`, `verify_notarized(context, ancestry) -> bool`, whose default calls `verify`, called on the `Stage::Certified` path. Existing applications are unchanged. Its documentation says that a quorum has already voted for the block, so checks that only decide whether to vote for a fresh proposal can be skipped, and that `verify`'s verdict rules still apply. A wrapper application must forward it, as with `prepare`.

What the change does not cover: a certification that claims a gate reuses the fresh `verify` already running for that round, so a check inside that call still applies.

We carry this for coded marshal as a small local patch (about 20 lines of code, plus a test with `RecordingVerifyingApp`) and would be glad to send a PR covering both marshal variants.
