# Codex re-review: signer spec, third pass (PR #4)

You rejected PR #4 twice:
- at `33ac5ba`;
- at `36ec2a5`.

Both reviews are in `prompts/reviews/signer-spec-codex-findings.md`, the second under "Round 2". Review only the changes made in response to round 2.

**Attach:**
- `CLAUDE.md`;
- `prompts/reviews/signer-spec-codex-findings.md`;
- `docs/spec/signer.md`;
- `docs/spec/consensus.md`;
- decisions `0005`, `0007` and `0010`;
- the diff from `git diff 36ec2a5..HEAD`.

Commonware is pinned at `2a4fd93`. Treat `CLAUDE.md`'s hard rules as fixed.

**Owner decisions (do not reopen unless one breaks a hard rule):**
- Decisions 0004, 0008 and 0009 stand, as in round 2. F1 is closed before M5.
- **Your blocker.** Conflicting own votes found at replay are closed by Patch 4. It is a few lines in `Round::replay`, also drafted as upstream issue 3. It covers views above the replay floor; views at or below it are finalized and never signed again (0010).
- **Joint rollback.** AR3 now covers any joint rollback of the signer record and journal, and a same-epoch journal-only rollback to a non-empty prefix. The "restored key is retired" rule is enforced by the wizard path, not by detection. No durable record outside the data directory.
- **Reports.** Restart reports carry a 32-byte declaration ID.

**Check each round-2 finding is closed:**
1. **Patch 4 (consensus spec, signer J4):** does it stop on two different own notarizes or own finalizes for one view, in either order, while still accepting an own vote plus a certificate for another proposal? Is the floor scope argument sound?
2. **AR3, T2, T5:** are the gap and the test expectations now accurate for joint and journal-only rollback, in the same and earlier epochs, with and without handoff records?
3. **C6:** predecessor eligibility (K1 for the old chain) before rebinding, the genesis persisted before the rebind, and idempotent recovery. Can any crash point erase a retirement trigger or retire a healthy key? Does K1 step 4's old-chain refusal now always find a durable genesis?
4. **C1–C2:** the declaration ID, the highest certificate kept per validator regardless of arrival order, no rotation applied when a validator's reports disagree, and the caps checked before any signature work.
5. **K5–K6:** retirement always leaves BINDING without KEY, including for a record that had no BINDING, and `rotate-key` resumes interrupted cleanup before any start.
6. **A2:** USB detection scoped to guest-visible devices in WSL2. **0007:** the consensus key's roles (votes and the handshake) match D2 and the design.
7. **Finalize pass bar:** an ordered in-process trace of `block_durable` and `finalize_sent` instead of timestamps.
8. **Tests:** T2, T5, T7, T11 and T14, and the new tests named under J4, K5, K6, C1, C2 and C6. Does every rule name a test?

## Output

Keep it under about 500 words.
1. Verdict: approve, approve with fixes, or reject.
2. Findings table: severity | rule | issue | evidence | smallest fix. Only for the items above or for new problems the fixes introduce.
3. Mark anything you cannot verify as "unverified".
