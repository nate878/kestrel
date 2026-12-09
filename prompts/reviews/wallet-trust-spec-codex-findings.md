# Codex review: wallet-trust spec, PR #7

## Round 1 (at `5ec255a`): reject

Saved verbatim on 2026-12-08. The paste's link placeholders are removed, and its tab-separated table is shown as a Markdown table. The owner's decisions on this round are in decisions 0016–0019, the spec's Open questions section and `docs/STATUS.md`.

---

Verdict: REJECT — spec corrections required

Reviewed: PR #7, 5ec255a, including CLAUDE.md, wallet-trust, decisions 0011–0015, signer, consensus, relevant design sections and Commonware source at 2a4fd93.

The overall architecture is sound in direction. Keep the MMR, QMDB verifier, three-key architecture and staged implementation. However, several correctness requirements must be resolved before freezing the formats.

1. Findings

| Severity | Spec rule | Issue and evidence | Smallest fix |
| --- | --- | --- | --- |
| High | C3, §Security argument, OQ1 | The 154-hour window is not yet justified. D4 covers same-view conflicts only; cross-view accountability and historical stake liability remain unspecified. The calculation also omits validator timestamp uncertainty. | Make the window conditional on a reviewed staking/accountability invariant, including evidence inclusion and timestamp error. Gate M3 on it. |
| High | C4, decision 0013 | Contradictory checkpoint precedence. C4 permits checkpoint adoption following unavailable catch-up data, while decision 0013 forbids overriding a usable anchor. | Preserve the usable anchor; report unavailable catch-up data. |
| High | S1, decision 0015 | A certified account nonce does not establish that a particular payment succeeded. This violates the authenticity promise. | Before receipt verification ships, report nonce advancement without claiming payment verification. |
| High | E2–E4 | Height-to-epoch validation is not an explicit wallet verification predicate. Handoff boundary validation is conditional, and intermediate anchors lack explicit monotonicity requirements. | Require canonical epoch mapping, terminal boundary validation and monotonic anchor progression. |
| High | A3–A4, decision 0012 | The sequence partition is internally consistent, but the security claim about compromised R is incorrect. A3 authorizes R to replace C before revocation. | Correct the threat model and define revocation’s effect on previously established trust. |
| Medium | C2, C5 | C2’s strictly increasing checkpoint-height requirement conflicts with C5’s requirement to detect conflicting checkpoints for the same epoch. | Perform authenticated conflict detection before monotonic acceptance filtering. |
| Medium | A5, X1 | Binary re-keying and chain resets lack complete sequence-state semantics. Trust updates are network-wide, while trust state is chain-specific. | Preserve network-wide revocation state across chain resets; specify binary key-generation precedence. |
| Medium | E4, H2, failure handling | Sync requirements do not define the atomic relationship between trust state, trust log and saved proofs. | Specify the durable commit point, recovery ordering and interrupted-append treatment. |
| Medium | B1 | Response sizes and attempt counts are bounded, but request deadlines and command-wide resource budgets are absent. Finalization also lacks a dedicated fuzz target. | Define cumulative byte, verification and time limits; fuzz the bounded certificate decoder. |
| Medium | HeaderV1, signer Signed subject | Wallet-trust specifies the 100-byte coding commitment, but signer still specifies a 32-byte payload. Line 456 acknowledges this without correcting it. | Update the authoritative signer format in this PR. |
| Medium | Scheme 1, decision 0014 | Wrapping QMDB’s root versions it, but does not establish deterministic commitment generation or snapshot compatibility. | Specify canonical operation ordering and require S4 root-equivalence tests. |
| Low | RT6, OQ5 | Phrase-only restoration promises seven days of receipts while explicitly disclaiming completeness. | Describe seven days of available, individually verified receipts. |

2. Commonware citation verification

Verified against 2a4fd93

Coding commitment layout, Finalization encoding, finalize namespace, participant ordering, Epocher interface, marshal epoch checks, QMDB presence/absence verification, BMT verification, MMR inclusion verification, 122-digest bound and pinned-node retention.

Corrections required

Proposal encoding is in consensus/src/simplex/types.rs:732–737, not the ambiguous types.rs:712–735. The marshal check does not replace the wallet’s own epoch validation. Commonware’s certificate interface does not establish Kestrel’s weighted-verifier correctness.

Windows limitation confirmed

QMDB requires std; native consensus dependencies include runtime and storage, whose Tokio backend imports Unix-specific APIs.

Relevant pinned sources: Consensus types, Simplex types, MMR verifier, QMDB verifier.

3. Sizes and arithmetic

The committee sizes of 9,497 and 27,099 bytes and equal-weight quorums of 5 and 14 are correct.

The maximum finalization size needs correction: its 128-byte overhead allowance does not cover the maximum proposal encoding plus signer bitmap. Derive it from Commonware’s Finalization::max_encode_size.

Unverified: measured proof sizes, S4’s sub-1-MB target, Patch 2 implementation, exact QMDB instantiation and full cross-platform execution.

4. Missing tests

* Trust-window boundary with timestamp uncertainty and historical stake liability.
* Checkpoint precedence when catch-up data is unavailable.
* Nonce advancement without confirmation of the requested payment.
* Revocation persistence across restart, binary replacement and chain reset.
* Incorrect epoch boundaries and non-monotonic anchor progression.
* Crash before, during and after each trust-state commit.
* QMDB root equivalence across replay, restart and snapshot restoration.
* Certificate decoder fuzzing, request deadlines and cumulative resource limits.

5. Anything to simplify

* Define one authoritative anchor-acceptance predicate reused by checkpoints and catch-up.
* Derive all proof and certificate bounds from canonical format constants.
* Keep the existing staged wallet build; no additional cryptographic mechanism is needed.

Merge recommendation: Hold PR #7 until the High findings are closed and the remaining format ambiguities are resolved. S4 can qualify the implementation and performance, but it cannot substitute for the missing trust-window argument.

No repository changes were made. Attachments were absent, so I reviewed the matching repository revision instead. This was a static specification review, not an executed test or formal proof.

## Round 2 (at `5922977`): four High findings

Codex's verbatim round-2 text was not available to Claude; it was not in the owner's message or on the pull request. This is the owner's summary, saved on 2026-12-08. Paste the verbatim review here to complete the record. The owner closed review after this round: no round 3.

### High

1. **C2–C4.** A candidate checkpoint must itself satisfy C3, being within the window, before adoption.
2. **E4–E5.** Recheck anchor usability before every trust transition and before any verified current-state output.
3. **H2.** Received ✓ requires `status = 0` and the correct payment type, as Sent ✓ does.
4. **W3 and A4.** Any trust-state commit that adds or changes a revocation syncs the Metadata store twice, so both copies hold it, as in the signer spec's K5. Both copies invalid fails closed.

### Follow-ups

- **A4.** Replacing C suspends trust established through the old C, as action 2 does.
- **C2.** Separate recorded checkpoints from adopted ones.
- **H3.** The label is "Nonce advanced; payment unconfirmed".
- Add the four regression tests Codex listed. Codex's list was not available. T12 (a)–(d) adds one regression per High finding above; check it against the verbatim list.

The owner's decisions are recorded in decision 0020.
