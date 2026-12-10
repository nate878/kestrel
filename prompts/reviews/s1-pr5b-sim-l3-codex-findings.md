# Codex findings: S1 PR 5b (#21), the L3 recovery checks and T3–T6, T17

Reviewer: Codex, diff mode, ran the tests. Prompt: `prompts/reviews/s1-pr5b-sim-l3-codex.md`. Saved verbatim below.

---

## Verdict

**Approve with fixes.** I reviewed PR #21 at `18a3c11` against its current base, `fa32318` from PR #20. The red and green results reproduced. The main fixes are to make the L3 tests prove which reply moved the voter and to measure T17’s open asks directly.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [sim/src/l3.rs:80](/workspace/kestrel/sim/src/l3.rs:80) | Byte equality can credit a reply that arrived after the voter left. | `left_by` searches the full report history, including replay. A notarization can move the voter while its stalled nullification ask remains open, so a later reply with identical bytes can still be counted. | Record the reply identity and the actual view transition in one ordered trace. |
| Medium | [sim/src/l3.rs:157](/workspace/kestrel/sim/src/l3.rs:157) | The off check can miss a view exit. | It checks for a later vote, which may never be sent before the deadline. T4 starts its 30-second timer at startup. | Start the observation window at the first stall and assert directly on view transitions. |
| Medium | [T6](/workspace/kestrel/sim/src/scenarios/t06_kill.rs:42) | The assertions overstate crash coverage and progress during downtime. | Finality is sampled after the victim restarts and votes. The block-write marker is set before the artificial delay and `open`, so a counted kill can occur before any write. | Sample peer finality before restarting. Add deterministic crash points around block writes and journal sync. |
| Medium | [T17](/workspace/kestrel/sim/src/scenarios/t17_long_stall.rs:27) | The gauge sum does not establish the open-ask bound or retirement. | Commonware counts pending and active network fetches by key. It removes a response from `active` before the consumer rules on it, while subscribers can remain open. The cycle check also accepts a previous cycle’s stall. | Count outstanding stalled subscribers through delivery and retirement, and require a fresh stall for each checked cut. |
| Low | [H1](/workspace/kestrel/docs/spec/consensus.md:311) | The release exclusion is stated too broadly. | The current node has no Commonware dependency. A future build that unifies `mocks` and enables debug assertions will append to the logs even outside `with_l3_off`. | Scope log capture to simulation runs and enforce the planned M1 feature check when the node gains the dependency. |
| Low | [T3](/workspace/kestrel/sim/src/scenarios/t03_cut.rs:53) | The `f + 1` assertion checks less than the spec’s full cut. | It skips two seconds and compares only the global maximum, which can hide a new local report below that maximum. | Specify the in-flight grace period and compare per-node finalization reports after it. |
| Low | [T4](/workspace/kestrel/sim/src/scenarios/t04_selective.rs:48) | The selective-delivery test can pass when the affected views are nullified. | It checks that D never signs a notarize and votes again. It does not establish that the intended recipients assembled the withheld notarization. | Require peer notarization and continued finalization in the filtered segment. |

H3 intercepts stalled reports before resolver state changes. The certificate filter blocks L2 retry certificates, while ordinary repair can still return newer certificates for older keys. The off results are bounded evidence for these seeds. Answering `false` actively triggers failed-certification recovery. Under the pinned one-view terms, while refusal holds, `produce(v)` can return only `v`’s nullification or no reply. [Pinned resolver state](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/resolver/state.rs:325)

## Missing tests

- Deliver identical certificate bytes after the voter has already left, including across a restart.
- Exercise an L3-off view exit with no subsequent vote before the deadline.
- Sample a T17 ask while its reply awaits a consumer verdict.

## Simplify

- Snapshot each member’s synced-block set once before T6’s finalization loop.

## Verification

- `18a3c11` passed `cargo test -p kestrel-sim --locked` with five parallel threads and `cargo nextest run -p kestrel-sim`. Each passed 39 tests and skipped or ignored 4.
- `7058897` failed all six regular L3-off halves with `with L3 off, it left view …`. T3 left view 12 in both variants, T4 left 14, T5 left 1, and T6 left 11 by finalization and 12 by nullification. The immediate successor `e3ab3ff` passed all 39 regular tests. [Red log](/tmp/kestrel-review.XuZkwYky/red.log)
- `scripts/vendor-check.sh` passed for Commonware `2a4fd93` plus all three patches. The upstream suite passed in CI for this head. [Upstream CI](https://github.com/nate878/kestrel/actions/runs/48575242004/job/149254036663)

T5/B4 and T6/B2 are documented PR 5c deferrals. F3 owner approval, native Windows simulation behavior, and nightly-length runs are unverified in this review. Both checkouts are clean. No pushes were made.

---

## Owner's instructions (2026-12-10)

Apply on `spike/s1-sim-recovery`:

- l3.rs: record the counted reply's identity and the voter's actual view transition in one ordered trace; credit L3 only if that reply caused the transition. Test: identical bytes delivered after the voter already left, incl. across a restart.
- L3-off check: start the window at the first stall and assert on view transitions directly, not on a later vote. Test: a view exit with no following vote before the deadline.
- T6: sample peer finality while the victim is down (before restart); set the block-write marker only once a write has actually started; add deterministic crash points around block writes and journal sync. Simplify: snapshot synced-block sets once before the finalization loop.
- T17: count outstanding stalled subscribers through delivery and retirement (not the fetch gauges); require a fresh stall for each checked cut. Test: sample an ask while its reply awaits the consumer's verdict.
- H1 wording: log capture is scoped to simulation runs; the M1 feature check enforces exclusion once the node depends on Commonware.
- T3: specify the in-flight grace period and compare per-node finalization reports after it. T4: require peer notarization and continued finalization in the filtered segment.
- Patch 5 approved, with one change: cap the hook logs (fixed maximum entries), so even a debug build that pulls mocks can't grow them without limit.

Push, confirm CI green, stop. No further Codex round; the owner verifies.
