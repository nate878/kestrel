# Codex re-check: storage spec after round 1 (PR #25)

Your round-1 review is saved verbatim in `prompts/reviews/storage-spec-codex-findings.md`, with the owner's instructions on it. The spec has been revised to answer every finding. This is the one re-check before the owner's approval.

**Attach:**
- `CLAUDE.md`;
- `prompts/reviews/storage-spec-codex-findings.md`;
- `docs/spec/storage.md`;
- `docs/decisions/0024-storage-spec-choices.md` (O-S1 reworded);
- `docs/spec/wallet-trust.md` (State proof, Receipt, Test plan T1 and T2, Changelog);
- `docs/design/kestrel-testnet-plan.md` (State storage; Build plan, S4 row);
- `docs/spec/signer.md` J4 and `docs/spec/consensus.md` W1 and B3, for reference;
- the diff from `git diff fb20a13..HEAD -- docs prompts`.

Commonware is pinned at `2a4fd93`. Treat `CLAUDE.md`'s hard rules as fixed.

## Merge rule

Only a Blocker or High finding blocks merge. Blocking means one of three things, under the spec's assumptions:
- a node could finalize, publish or serve state that is not executed, validated and durably committed;
- a syncing node could install data not authenticated by a certified header;
- network input could cause unbounded work, queues or retries.

Label everything else "follow-up". It is recorded and does not block merge.

## Owner decisions (do not reopen)

- Decision 0024:
  - variable-size QMDB;
  - both wallet-trust corrections (QMDB bagging, the 32-byte receipt account fields);
  - O-S1 as corrected: the two `exclusion_proof` panics are invariant checks, with no patch and no upstream issue, and a proof-task panic must exit the process.
- No historical state proofs. Payments are proved historically by receipts (Q6).
- S4 runs live consensus at 7 and 19 validators, and keeps the 20-member byte targets with signed wallet fixtures.
- The Limits table's values are testnet constants that S4 tunes.
- S4 stays on `2a4fd93`, and everything is re-run when the pin moves (V2).

## Check

1. **Each round-1 finding:** is it closed by the cited rule? Y1, Y2 and Y3–Y4; G1–G4 with M2; M2's before and after checks; Q1; P2–P4 and the Limits table; the failure table and F1; the design and the S4 pass bar.
2. **Y1:** does `OpsRootWitness` together with the final-commit floor check actually prove that the target is X's state? Is the 256-operation alignment the right "safe start" for 32-byte chunks?
3. **G1–G4:** is there any crash point or ordering in which a block is published or served before G2's commit, or in which restart serves without the boundary check?
4. **Q7 and P6:** is CW's `catch_panics` off enough to make a proof-task panic exit the process on the tokio runtime? Mark it unverified if you cannot run it.
5. **Citations:** any Commonware citation that does not support its claim.
6. **Missing tests:** does the test plan, with T13, now cover your round-1 list?

## Output

Keep it under about 500 words.
1. Verdict: approve, approve with fixes, or reject. Reject only for a merge-blocking finding.
2. Findings table: severity | blocks merge (yes/no) | rule | issue | evidence | smallest fix.
3. Mark anything you cannot verify as "unverified".
