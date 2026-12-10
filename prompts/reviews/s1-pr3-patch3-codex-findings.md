# Codex findings: S1 PR 3 (#18), Patch 3 local certificates and the stalled-view fetch

Reviewer: Codex, diff mode, ran the tests. Prompt: `prompts/reviews/s1-pr3-patch3-codex.md`. Saved verbatim below.

---

**Verdict for PR #18 (`0da7d79`): approve with fixes.** Fix the uncapped retirement backlog and the recovery counter race before merging.

### Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [resolver/actor.rs:380](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/resolver/actor.rs:380) | L3 can accumulate an uncapped queue of retirement commands under backpressure. | Every accepted higher stall submits a boxed `Retain`. Commonware prunes older queued fetches, then appends every predicate to `modifications`. The retry interval limits the arrival rate. The 10,000-stall test applies each retain synchronously and bypasses this queue. [Pinned Commonware ingress](https://github.com/commonwarexyz/monorepo/blob/2a4fd93e2253748188ebcb17fe6ce9e4d7eff7bc/resolver/src/ingress.rs#L202-L209) | Coalesce pending stalled retirements to the highest view before admitting the replacement fetch. |
| Medium | [resolver/actor.rs:511](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/resolver/actor.rs:511) | An in-flight reply can increment the counter after its stalled ask has settled. | A covering nullification can settle the stalled ask while the notarization kind remains unsettled, so `key_settled` allows processing. A queued delivery still carries `Until::Stalled`, and `count_recovery` runs even when the code drops the verdict because the entire snapshot was already settled. | Before applying the reply, record whether its stalled subscriber is still unsettled. Require that for the increment, including on mixed-subscriber keys. |
| Low | [T3–T6](/workspace/kestrel/docs/spec/consensus.md:416) | The counter cannot identify which certificate moved the voter. | It records the first eligible reply by kind before the voter processes it. A different certificate can advance the voter. | In PR 5, correlate the stalled reply with the certificate the voter used to leave the view. Keep the counter for the first-reply measurement. |

The nullify retry’s entry certificate is the sole certificate-channel send. I traced certificate journaling, reporting and resolver handoff through the existing admission and replay paths. The diff preserves vote sync-before-send, quorum, signature verification and finalization gates. [voter/actor.rs](/workspace/kestrel/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1008)

The active stalled-ask bound holds. Higher views retire lower asks before fetching, settled views skip the fetch, and a floor raise preserves the ask. Overflow retains the highest stall, finalization removes covered stalls, and replay-marker ordering is preserved. A notarization delivered to a stalled-only ask reaches the voter and produces `Unresolved`, which retries without changing the peer’s score. The pinned engine constructs a fresh resolver per epoch-scoped instance. Production epoch rollover remains **unverified** end to end. [Pinned resolver engine](https://github.com/commonwarexyz/monorepo/blob/2a4fd93e2253748188ebcb17fe6ce9e4d7eff7bc/resolver/src/p2p/engine.rs#L453-L530)

Both exact-name exceptions qualify under F2. The trace adaptation preserves the ordering assertion. The spec edits match the owner’s PR description, including the test-only switch deferred to PR 5. [PR #18](https://github.com/nate878/kestrel/pull/18)

### Missing tests

- Backpressure the real resolver mailbox across many higher stalls and assert bounded pending retirements and at most one active stalled ask.
- Exercise a late reply after settlement, mixed subscribers, and the finalization counter label.
- Preserve the excepted restart test’s reporter and resolver deduplication assertions, and exercise a nullification as the retry entry certificate.
- Have the L1 test assert the exact forwarded certificates, reporter events and journal replay.

### Anything to simplify

- Merge the adjacent L3 paragraphs that repeat why stalled views only rise, and update the voter comments that still call routine certificate reporting a broadcast.

**Verification.** Local Linux runs passed `cargo test -p kestrel-consensus` (40 passed, 1 ignored), `scripts/vendor-check.sh`, and `scripts/vendor-upstream-tests.sh` (1,329 passed, 312 skipped, including two named exceptions). GitHub CI passed, with consensus excluded from native Windows. Red-state executions are **unverified locally**. The checkout is clean. [CI run](https://github.com/nate878/kestrel/actions/runs/48456274599)
