# 0004: Single-section journal damage is open finding F1, closed before M5

Date: 2026-12-08
Status: accepted

## Context

On replay, Commonware's segmented journal checks every page's checksum. When a page fails, the failure is detected, but recovery cannot tell it from a crash's torn write. Commonware's own test helper documents that an in-flight sync can lose an interior page while later pages persist (`runtime/src/utils/buffer/paged/mod.rs:150-152`). So recovery truncates the section at the first failing page, even when valid pages follow, and succeeds with only a warning (`storage/src/journal/segmented/variable.rs:405-407`, `660-737`; test `2311-2370`).

Synced votes lost to real damage inside one section are therefore dropped, not reported. A patch limited to "the newest section's tail" would retire keys after ordinary crashes, because the voter often writes older sections, for example certification results for earlier views (`consensus/src/simplex/actors/voter/actor.rs:646-666`).

## Decision

- **Open finding F1.** This gap is an explicit, time-boxed exception to the hard rule "corruption stops the node". It must be closed before M5, by an upstream Commonware fix or by Kestrel's own. It is listed in STATUS and in the design's security section.
- **No patch now.** Until then, Kestrel uses Commonware's recovery unchanged. Damage that Commonware detects and does not repair still stops the node: decode failures, conflicting replays and I/O errors.
- **Upstream issue.** We draft an issue describing the gap (`docs/spec/consensus.md`).

## Alternatives considered

- **Fatal unless the damage is the newest section's torn tail:** rejected; it false-positives on ordinary crashes.
- **Fatal when more than one section is damaged:** deferred; it is a candidate fix for F1, but only narrows the gap.
- **A separate Kestrel vote record cross-checked at startup:** deferred; it is a candidate fix for F1 if upstream does not move. It is new local machinery.
- **Accept the gap permanently:** rejected; corruption must stop the node before the public testnet.

## Consequences

Nothing to maintain locally during the friends testnet. F1 blocks M5 until it is closed. Close it when Commonware adds a durable synced-length marker or an equivalent, or else choose one of the deferred alternatives in a new decision.
