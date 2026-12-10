# Codex review: S1 PR 3, Patch 3 local certificates and the stalled-view fetch (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** S1 pull request 3 of 5. It adds `vendor/commonware-consensus.patches/0003-local-certificates.patch` and applies it to the vendored crate. This is the first patch to change upstream files. `scripts/vendor-check.sh` (F1) checks that the vendored tree is exactly the published crate plus the patch. The first commit is the red state: the spec's unit tests against stubs.
- **L1:** the voter's broadcast phase (`voter/actor.rs`, `notify`) no longer sends notarizations, nullifications or finalizations. It still journals and reports them and gives them to the resolver.
- **L2:** a nullify retry still broadcasts its entry certificate.
- **L3:** on the retry branch of `timeout`, the voter sends the resolver `Stalled { view }`. The resolver (`resolver/actor.rs`, `stalled`) keeps at most one `Ask { kind: Nullification, until: Until::Stalled }`. It retires stalled asks below the view, then fetches the view untargeted unless it is settled. A stalled ask retires on a covering nullification or a finalization at or above its view, not on a floor raise. In the mailbox overflow queue (`resolver/ingress.rs`), a `Stalled` replaces a lower queued one.

Check especially:
- that no path still sends a routine certificate on the certificate channel, and that every certificate the voter holds still reaches the journal, the reporter and the resolver (L1). The entry certificate on a nullify retry is the only certificate broadcast left (L2);
- the "at most one stalled ask" bound (L3) on every path. That covers repeats, a lower view, a settled view, and a retire through `Settled`, `Finalized` and `Raised`. The handler tracks the last stalled view in a field instead of asking the resolver. It ignores a report at or below that view, which relies on the spec's "stalled views only rise". Is that sound under mailbox overflow and reordering?
- that the retire predicate "stalled and key < v" is monotonic, as `retire` requires, given that stalled views only rise;
- that a stalled ask answered by a notarization gets `Outcome::Unresolved`. That is CW's ordinary behaviour for a kind mismatch: it retries without changing the peer's score. The voter still receives the notarization. Confirm that this does not leak an ask or score honest peers down;
- the overflow rule: a queued finalization still drops a lower `Stalled`, and `Replayed` ordering is unchanged;
- that `Stalled` adds no unbounded queue, retry or allocation driven by network input (hard rule). It is sent once per nullify retry, at the voter's `timeout_retry` rate, and coalesced in overflow;
- the F2 exceptions. Two upstream tests are excepted because they wait for a routine broadcast. One ordering test is adapted to the renamed "reporting nullification" trace instead of excepted. Upstream match arms gain the new variant. Is any exception broader than F2 allows, or any adaptation hiding a real regression?
- the flagged items, for which the spec was not changed:
  - ignoring a stalled report at or below the last one;
  - the `kestrel_l3_recovered_total{kind}` counter and the "L3 disabled" switch that T3–T6 need, both left to PR 5, because L3 lists the handler, message, variant and overflow rule as the patch's only resolver changes.

**Attached:**
- `CLAUDE.md`, `vendor/README.md`, `vendor/commonware-consensus.patches/README.md`
- the spec pages this touches: `docs/spec/consensus.md`, rules F1–F2 and L1–L5, the patch table, and "L3 recovery checks (T3–T6)"
- the diff, from `git diff main...HEAD -- . ':!vendor/commonware-consensus.patches/0003-local-certificates.patch'`. The patch file repeats the vendored diff; review its header separately with `git show HEAD:vendor/commonware-consensus.patches/0003-local-certificates.patch | sed '/^diff --git/,$d'`.
- the test results from the pull request description

## Check

1. **Correctness against the spec.** In diff mode, does the code do exactly what the spec says, no more and no less? In spec mode, is every rule precise, testable and complete?
2. **Safety.** Does anything weaken a hard rule in `CLAUDE.md`? Pay most attention to:
   - signing durability;
   - quorum;
   - finalizing only executed and stored blocks;
   - signature formats;
   - determinism;
   - corruption handling;
   - bounds on network input.
3. **Failure paths.** Check crash at each write, malformed input, timeouts, resource exhaustion, and differences between Linux and Windows.
4. **Tests.** Does every safety rule touched have a failing-first test, vector or model case? Is anything untested that should be?
5. **Simplicity.** Is anything more complex than it needs to be, or duplicated, or abstracted without two real uses?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
