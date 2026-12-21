# M1 L3 first timeout (#93): Codex round 1 of 3

Verbatim. Disposition: approve with fixes, no High. Medium (T3 bar) fixed: distinct finalizations across all members after the grace period, none new during the cut; spec T3 row updated. Lows fixed: L3 trigger wording (a timeout that constructs a nullify), patch header repeat wording, rationale scoped to a late joiner without the leader vote, certificate evidence or a verified quorum; mailbox comment, consensus CLAUDE.md, STATUS. Missing test (one Stalled per nullify; the None path) added before round 2: `stalled_view_requests_current_view` now pairs every nullify in 450 ms (the first and each retry) with exactly one earlier `Stalled`, and `timeout_without_nullify_asks_nothing` runs a verifier-only voter, whose timeouts construct no nullify, for 2 s with no `Stalled`. Each fails on its mutation (`Stalled` only on the first attempt; `Stalled` above the construct guard).

---

## 1. Verdict

**Approve with fixes.** The L3 code change preserves vote durability and the resolver’s bounds. T3 still checks that finality stops advancing during the cut, but its assertion is weaker than its failure message and the current test plan claim.

- **Trigger and durability.** `timeout` sends `Stalled` exactly once after `construct_nullify` succeeds, on the first attempt and every retry. The `None` path sends nothing. The pre-append message carries the view and triggers a certificate fetch. The signed nullify still goes through journal sync before publication. [Voter timeout](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:606) · [Sync and publish](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1484)
- **Bounds and load.** The overflow keeps one `Stalled`, at the highest queued view. The resolver advances its accepted view only on a strictly higher report, keeps one pending retirement, and waits for retirement before admitting a replacement. A repeat can admit an already-deferred replacement. Each member can now open one ask in a view it previously left before its first retry, such as an offline leader’s view. Longer stalls can start the existing paced network retries earlier. Repeated voter timeouts add no separate fetch. [Overflow policy](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/resolver/ingress.rs:177) · [Resolver admission](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/resolver/actor.rs:406)
- **Patch stack.** Patch 3’s trigger matches its hunk, with the eligibility qualification below. I reversed both stacks in memory to the same base, then reapplied `0003`–`0007` and matched all 16 touched files byte for byte. The published archive checksum, full `vendor-check` rerun, and runtime test results are **unverified** in this review.

## 2. Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [T3 assertion](/home/nate/kestrel-wt/l3first/sim/src/scenarios/t03_cut.rs:60) · [T3 test plan](/home/nate/kestrel-wt/l3first/docs/spec/consensus.md:480) | The maximum-view assertion can miss a newly reported finalization at or below the grace-period maximum. | The split is 3/4 seats and 12/13 stake, both below W2/W3’s quorum of 5 seats and 17 stake. The new bar catches forward progress and permits L3 catch-up. The old counts also caught first reports below the maximum. The end-of-run chain check catches forks, but a newly reported same-chain ancestor can pass both checks. | Snapshot distinct `(view, payload)` finalizations across all members after grace and reject new identities during the cut. This permits another member to report an already-known finalization. Update the test-plan row and assertion message to describe that observable. |
| Low | [L3 trigger](/home/nate/kestrel-wt/l3first/docs/spec/consensus.md:242) · [Patch 3 header](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus.patches/0003-local-certificates.patch:8) | “Every timeout” omits the construction guard. The header also says repeats “change nothing.” | `construct_nullify` can return `None`. A repeated report can admit the latest deferred fetch once retirement completes. | Say “whenever a timeout constructs a nullify, including the first attempt and every retry.” Say repeats never advance the accepted view or open a duplicate ask. |
| Low | [L3 rationale](/home/nate/kestrel-wt/l3first/docs/spec/consensus.md:264) | The explanation overstates the leader-vote and current-view requirements. | With rotating terms, future rounds can buffer votes through `v + 3` without a leader stamp. The verifier also accepts an authoritative proposal from a certificate, allows an already verified quorum, and can process retained past rounds above local finalization. [Batcher processing](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/batcher/actor.rs:684) · [Certificate handling](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/batcher/round.rs:127) | Scope the rationale to the late joiner that lacks the leader’s proposal, authoritative certificate evidence, and an already verified quorum. |

## 3. Missing tests

The voter test checks for an early `Stalled` and allows one to four later messages. It can miss a skipped retry or an extra send. Pair each observed nullify with one `Stalled` and cover a timeout where construction returns `None`. The staggered-start test correctly measures the 3 s bar from the late member’s own launch. [Voter test](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/mod.rs:14940) · [Staggered-start test](/home/nate/kestrel-wt/l3first/sim/src/scenarios/m1_staggered_start.rs:110)

## 4. Anything to simplify

Keep the one-call move. Replace the retry-only mailbox comment and crate guidance, and condense the superseded options in `STATUS.md` to the accepted decision and current bar. [Mailbox comment](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/resolver/ingress.rs:313) · [Crate guidance](/home/nate/kestrel-wt/l3first/crates/consensus/CLAUDE.md:9) · [Status](/home/nate/kestrel-wt/l3first/docs/STATUS.md:7)
---

# Round 2 of 3

Verbatim. Disposition: approve with fixes, no High, no Medium; Lows applied without another round (process rules). Comment and spec-history wording qualified (a timeout that constructs a nullify). The pairing test's doc now claims only what it checks: each `Stalled` received after the previous nullify and no later than its own; L3 states no send order. The positive observation that a verifier-only voter reaches the `None` branch is answered, not added: at the pin Codex traced it (the 500 ms deadline is polled without a signer check, and the round enters `Decision::Nullify` before signing returns `None`), the voter emits no event or metric on that path, and adding one would put new production lines in Patch 3; the vendored crate changes only through reviewed patches. T3's `Proposal` simplification not taken (cosmetic).

## 1. Verdict

**Approve with fixes.** The production change implements decision 0049. The voter sends one `Stalled` after successful nullify construction, including on the first attempt. The signed vote still reaches journal sync before publication, and the resolver’s one-ask bound holds. T3 now checks the owner-approved set of distinct finalizations across all members before healing the cut. [Voter timeout](vendor/commonware-consensus/src/simplex/actors/voter/actor.rs#L606) · [T3 assertion](sim/src/scenarios/t03_cut.rs#L65)

## 2. Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [Voter pairing test](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/mod.rs:14968) | The test checks receive order and counts within the observation window. Its ordering assertion can pass when the voter sends `Stalled` after publishing the nullify. | The pinned `select!` polls the resolver branch first when both mailboxes are ready. Both receives can also share a simulated timestamp, satisfying `asked <= nullified`. The test does catch a missing first ask, skipped retries, and extra delivered asks in the exercised schedule. | Use one sender-side event sequence if the test is meant to assert send order. |
| Low | [Voter comment](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:604) · [Resolver mailbox comment](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/resolver/ingress.rs:313) · [Spec history](/home/nate/kestrel-wt/l3first/docs/spec/consensus.md:647) | The round 1 wording fixes are incomplete. | The normative L3 text and patch header correctly qualify the trigger, but the comments describe timeout alone. The spec history still presents the leader vote as universally required, although a verified certificate can supply the proposal. | Qualify both comments with successful construction and shorten the history entry to the trigger change. |

**Patch verification.** I checked the cached crate’s SHA-256 against the source manifest and Cargo index, confirmed its pinned VCS commit, and applied patches 0003–0007 in memory. All 130 files matched the vendored tree byte for byte. Patch 3’s header matches the trigger, repeat handling, and test names. Locked Cargo metadata resolves to the vendored crate. Fresh test runs, mutation results, and a fresh invocation of `vendor-check.sh` are **unverified**.

## 3. Missing tests

The verifier-only setup reaches `None` in the current code. Entering view 1 arms the 500 ms leader deadline, and the voter polls it without a signer check. The round enters `Decision::Nullify` before Ed25519 signing returns `None`, so it schedules retries too. Add one positive observation that the timeout reached the `None` branch. The existing silence assertions would also pass if a future change stopped polling timeouts for verifier-only voters. [Deadline setup](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/state.rs:384) · [Timeout dispatch](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1338) · [Retry state](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/actors/voter/round.rs:587)

## 4. Anything to simplify

Keep the one-call move. T3 can store `Proposal` directly in its `BTreeSet`. Commonware’s `Proposal` already implements `Ord` and includes the round, parent, and payload. [Proposal definition](/home/nate/kestrel-wt/l3first/vendor/commonware-consensus/src/simplex/types.rs:709)