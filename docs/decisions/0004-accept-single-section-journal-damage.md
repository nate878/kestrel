# 0004: Accept undetectable single-section journal damage; no storage patch

Date: 2026-12-08
Status: accepted

## Context

On replay, Commonware's segmented journal truncates a section at the first page that fails its checksum, even when valid pages follow, and recovery succeeds (`storage/src/journal/segmented/variable.rs:405-407`, `660-737`; test `2311-2370`). That matches its crash model, in which an in-flight sync can lose an interior page while later pages persist (`runtime/src/utils/buffer/paged/mod.rs:150-152`). But it means synced votes lost to damage inside one section are dropped silently. A patch limited to "the newest section's tail" would retire keys after ordinary crashes. The voter often writes older sections, for example certification results for earlier views (`actors/voter/actor.rs:646-666`).

## Decision

No Commonware storage patch. Damage that Commonware detects still stops the node, as it does today: decode failures, conflicting replays, I/O errors. Silent loss of synced data inside one section is accepted risk AR2, alongside drives that lie about flushes. We draft an upstream issue describing the gap (`docs/spec/consensus.md`).

## Alternatives considered

- **Fatal unless the damage is the newest section's torn tail:** rejected; it false-positives on ordinary crashes.
- **Fatal when more than one section is damaged:** not chosen; it is still a Commonware patch and only narrows the gap.
- **A separate Kestrel vote record cross-checked at startup:** rejected; it is new local machinery.

## Consequences

Nothing to maintain locally. The risk is the same class as a lying drive. Revisit if Commonware adds a durable synced-length marker or an equivalent fix upstream.
