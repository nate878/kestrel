# Patches to commonware-consensus

Each file is a `git diff`-style patch (paths `a/src/...`, `b/src/...`, relative to the crate root), applied in numeric order by `scripts/vendor-check.sh`. The numbers follow the spec's patch numbers. Patches 1 and 2 change no upstream file, so there is no `0001` or `0002`.

| File | Patch | Spec |
| --- | --- | --- |
| `0003-local-certificates.patch` | Patch 3: local certificates and the stalled-view fetch | L1–L5 |
| `0004-replay-conflicting-own-votes.patch` | Patch 4: stop on conflicting own votes at replay | R1–R3 |
| `0005-test-only-l3-hooks.patch` | Patch 5: the simulation's test-only hooks (L3-off switch, ordered trace, open stalled asks, crash points), compiled only into Commonware's tests and debug builds with `mocks`, inert outside `kestrel_test::capture`, logs capped | H1–H5 |
| `0006-skipped-verified-write-fails.patch` | Patch 6: a verified or notarized block write that stores nothing reports not durable | D1 |
| `0007-gate-cap.patch` | Patch 7: at most 16 unclaimed certification gates; registering one more drops the lowest round's, and a deferred verification behind it stops at its next wait; upstream issue commonwarexyz/monorepo#6241 | E1 |
| `0008-verify-notarized.patch` | Patch 8: coded marshal certifies a notarized block it has no verification for through `Application::verify_notarized` (default `verify`); upstream issue draft 7 | N1 |

`0003` arrived with S1 PR 3, `0004` with PR 4, `0005` with PR 5b, `0006` with M1 PR 0, `0007` with M1 PR 6 (decision 0044) and `0008` with the BV2 fix (decision 0050).

A patch file may also adapt an upstream test without excepting it, when the test checks something the patch keeps but names something the patch renames (a new enum variant in a match, a renamed trace). The header lists each adapted test.

Each patch file starts with a header, before the first `diff --git` line:
- what it changes and why, with the spec rules it implements;
- one `Excepted-test: <exact nextest test name>` line for every upstream test it makes fail on purpose, with the reason on the line above (F2). `scripts/vendor-upstream-tests.sh` skips exactly these.
