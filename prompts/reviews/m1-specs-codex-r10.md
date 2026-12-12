# Codex review: M1's specs, round 5 (spec mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at v2026.11.0, `2a4fd93`; consensus vendored in `vendor/commonware-consensus`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** spec.

**Context:** rounds 1–4 and their responses are in `prompts/reviews/m1-specs-codex-findings.md`. Since round 4, the owner decided every open question (decision 0033, "Owner decisions on PR #50"). The main change is decision 0034, the owner's answer to execution O-E3, which Codex round 4 raised:
- **Owner's direction:** add no new mechanism, and adopt how Commonware's marshal and alto store unfinalized blocks.
- **Votes:** vote safety stays in the vote journal.
- **Unfinalized blocks:** they need not be durable in Kestrel, because they can be fetched again.

**Review:** this is round 10. Rounds 5 to 9 and their responses are at the end of `prompts/reviews/m1-specs-codex-findings.md`. Check that each round-9 fix holds, especially the startup floor, the handover resume and the rebuild bound in execution AP3 and AP5, and look for anything the fixes broke. Review `git diff HEAD~6` on branch `m1/specs`, and in it:
- `docs/decisions/0034-unfinalized-blocks-in-marshal.md`, with its four-constraint argument;
- `docs/spec/storage.md`: G1, G2 step 1, G4 steps 5–6, G5 step 3, the Limits and failure rows, and the test-plan row;
- `docs/spec/execution.md`: V2's lookup, F2, AP1–AP3, the failure table and the settled questions;
- `docs/spec/network.md`: D4 and the settled O-N1;
- the approval marks in `docs/spec/signer.md` and `docs/spec/consensus.md`, decision 0033, and the design's aligned crash-safety and clock lines in `docs/design/kestrel-testnet-plan.md`.

## Check

1. **Decision 0034.** Verify every citation against the vendored and pinned Commonware source. Does the design meet the four constraints in execution O-E3's former text?
   - never drop a block whose finalize vote may still leave;
   - never drop a parent of a retained block;
   - crash-safe reclamation;
   - bounded bytes and replay, with a progress argument.
   Is the residual (unfinalized depth bounded only by how long finalization stalls) stated correctly? Does anything need a Commonware patch after all?
2. **Hard rules.** Does storage G1, together with marshal's durable copy, still meet the Finalizing hard rule ("finalize only a complete block that has been executed, validated and stored durably. A certified block reaches the write-ahead log before any state is published") and consensus B3 as written?
3. **Recovery.** Is the new G2 step 1 and G4 recovery crash-safe at every point? Consider:
   - a crash after h + 1's WAL write and before its boundary record;
   - a crash after the boundary record;
   - marshal's redelivery (G5) and its acknowledgement.
4. **Consistency.** Is there anything left that contradicts the new design: a stale reference to WAL writes at certification, to speculative bounds, or to replay of speculative blocks, in any spec, decision 0033 or the plan?
5. **The settled decisions.** Are they recorded consistently (O-N1 (a), AP4's narrowing, fees as placeholders revisited in M3, O-E2 and O-P1 in M3, signer and consensus approved with O1 open)?

## Rules

- Verify against the files and the pinned source. Do not guess, and mark anything you cannot verify as "unverified".
- Do not reopen settled owner decisions unless one breaks a hard rule.
- Do not suggest protocols that need n ≥ 5f+1.

## Output

Keep it under about 800 words.
1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | spec and rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
