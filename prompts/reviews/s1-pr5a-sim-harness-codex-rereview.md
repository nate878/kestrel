# Codex re-check: S1 PR 5a (#20) after your review (diff mode, fixes only)

Your review is saved verbatim in `prompts/reviews/s1-pr5a-sim-harness-codex-findings.md` (verdict: reject, harness assurance gaps). The branch `spike/s1-sim-harness` now answers it. **Check only these fixes.** Do not re-review parts of the change your findings did not touch.

Commonware is pinned at `2a4fd93`. Treat `CLAUDE.md`'s hard rules as fixed.

**Attach:**
- `CLAUDE.md`, `sim/README.md`;
- `prompts/reviews/s1-pr5a-sim-harness-codex-findings.md`;
- `docs/spec/consensus.md` ("Checked in every scenario", V10's evidence line, changelog) and `docs/spec/crypto.md` M2;
- the diff from `git diff c0ae28f..HEAD` (your review was of `c0ae28f`). The first new commit, `eec765a`, is the red state: the self-tests below, failing on the old harness;
- the test results from the pull request description.

## Owner decisions (do not reopen)

- The build profile (dependencies and `kestrel-crypto` at opt-level 2 in dev and test) stays.
- The mock application is for the safety tests only. PR 5c measures with Commonware's real coded block spreading and realistically sized dummy payloads at 300 payments/s.
- V10's second valid signature comes from a test-only hedged vote signer reachable only from dev-dependencies (`test-hedged-vote`).
- A CI check that a release node binary holds no Commonware mocks or test-only switch is an M1 item (STATUS).

## What changed, finding by finding

1. **High, M3** (`sim/src/finality.rs`, `ledger.rs`, `harness.rs`). The engine's reporter is CW's mock behind a tap (`observer.rs`) that records every `Finalization` report of every node. Each block's parent is read from the mock contents `(round, parent, nonce)`, which every proposal broadcasts to all through the relay; a relay recipient no node uses collects them. T12's hand-made blocks are recorded directly. `chain_violation` requires one block per view, follows the highest finalized block's ancestry by parent digest to a root (genesis or the configured floor), and requires every finalized block on it, at the view its contents name. An unknown ancestor fails. Self-tests: `cross_view_fork_fails` (your counter-example), `unknown_ancestry_fails`, `two_blocks_at_one_view_fail`, `one_chain_passes`.
2. **High, D4 and B3** (`ledger.rs`, `observer.rs`). Own votes (signer = the node's index) are judged at three places: the vote channel (as before), the batcher's report of each vote it accepts (`batcher/round.rs:209-214`; `publish_vote` hands own votes to the batcher before the network send), and replay's reports (`voter/actor.rs:1133-1165`; replay does not re-seed the batcher). B3 is checked at each of them. Self-tests: `ledger_sees_votes_handed_to_the_batcher` and `ledger_sees_votes_reported_at_replay` (the node's channel unwatched), `ledger_observes_own_votes_only`, and the D4 unit test now covers the same subject with other signature bytes.
3. **Medium, kill** (`node.rs`, `harness.rs`, README "Kill and storage"). A node is one spawned task; its application, engine and block-write tasks are spawned from that task's context, so they are its descendants and abort with it (CW `runtime/src/lib.rs:386`). `Sim::kill` aborts it, awaits its handle, then sleeps one tick: the deterministic executor polls every task the abort woke before it advances the clock (`deterministic.rs:554-660`). The README now states the storage model: each open copies synced contents only, so a kill loses unsynced writes, as a power cut does, which is stricter than kill -9. Self-test: `restart_during_certification_leaves_no_stale_writes_or_votes` (a 300 ms block write is in progress at the kill: no block synced or stored afterwards, no vote judged or sent, clean restart). T12 now waits until the restarted member has replayed before proposing, because relay registration now happens inside the node's task.
4. **Medium, T13 and unexpected stops** (`capture.rs`, `t13_replay.rs`, `harness.rs`). A panic hook records file and message. The stop cases require exactly one panic, raised in `simplex/actors/voter/round.rs` with Patch 4's message for the vote kind. The floor cases require none. `Sim::check` and T1 fail if any node the scenario still runs has stopped.
5. **Medium, V10 and T1** (`v10_equivocation.rs`, `capture.rs`, `harness.rs`). Mutations are made by name from the actual vote, with no probe; the hint-padding case asserts it applies. A fourth case is a second *valid* signature: `Scheme::sign_hedged_for_test` (feature `test-hedged-vote` in `kestrel-consensus` and `kestrel-crypto`; `compile_error!` without debug assertions). Each case asserts the changed vote's validity, no raw evidence report from any node (counted at the tap, before the mock reporter filters), no kept fault, and exactly six logged blocks of M, all "invalid signature": the same-subject, other-bytes branch (`batcher/round.rs:262-270`), captured from CW's `block!` log by a minimal tracing subscriber. `check_run` calls `assert_no_invalid` on every honest reporter, T1 included.

## Check

1. Does each fix close its finding? Could any check still pass while the rule it names is broken?
2. Is each self-test sound: does it fail for the stated reason on the old harness (`eec765a`), and pass only because of the fix?
3. Can the tap miss an own vote that leaves the voter? The README lists one known case: an own vote the batcher drops below its retained views is not reported, so it is judged only if it is also sent; it cannot enter a local certificate.
4. The `test-hedged-vote` feature: does it change any path that exists without it? Is the release-build refusal sufficient until M1's CI check exists? Can feature unification enable it in a node build that is not a test build?
5. Is the kill teardown argument right for CW's deterministic runtime: no task of the old node can poll after `Sim::kill` returns?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen the owner decisions above.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. Per finding 1–5: closed or not, with evidence.
3. New findings, if any: severity | file:line | issue | smallest fix.
