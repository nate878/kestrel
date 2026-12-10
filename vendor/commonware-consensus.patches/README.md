# Patches to commonware-consensus

Each file is a `git diff`-style patch (paths `a/src/...`, `b/src/...`, relative to the crate root), applied in numeric order by `scripts/vendor-check.sh`. The numbers follow the spec's patch numbers. Patches 1 and 2 change no upstream file, so there is no `0001` or `0002`.

| File | Patch | Spec |
| --- | --- | --- |
| `0003-local-certificates.patch` | Patch 3: local certificates and the stalled-view fetch | L1–L5 |
| `0004-replay-conflicting-own-votes.patch` | Patch 4: stop on conflicting own votes at replay | R1–R3 |

Neither file exists yet; each arrives with its own pull request.

Each patch file starts with a header, before the first `diff --git` line:
- what it changes and why, with the spec rules it implements;
- one `Excepted-test: <exact nextest test name>` line for every upstream test it makes fail on purpose, with the reason on the line above (F2). `scripts/vendor-upstream-tests.sh` skips exactly these.
