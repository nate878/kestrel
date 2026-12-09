# Codex re-review: signer spec after the scope cut (PR #4)

Your earlier reviews are in `prompts/reviews/signer-spec-codex-findings.md`. Since then the owner has cut the scope. Coordinated restart moved to M4 (decision 0007): the restart reports, the declaration ID, the restart genesis, the `authority-restart-report` and `release-genesis` roles, adoption and rebinding, and tests T7 and T11 are all gone. Do not review restart. Until M4, a halted testnet is reset with a fresh genesis and fresh keys.

**Attach:**
- `CLAUDE.md`;
- `prompts/reviews/signer-spec-codex-findings.md`;
- `docs/spec/signer.md`;
- `docs/spec/consensus.md` (requirements and Patch 4);
- decisions `0003`, `0004`, `0005`, `0006`, `0007`, `0008`, `0009` and `0010`;
- the diff from `git diff 36ec2a5..HEAD`.

Commonware is pinned at `2a4fd93`. Treat `CLAUDE.md`'s hard rules as fixed.

## Merge rule

Only Blocker or High findings on **honest-crash safety** block merge. Honest-crash safety means that while A1 holds, a validator that crashes, loses power or is shut down at any point, alone or with the whole committee:
- never signs two votes the D4 table lists as conflicting;
- never sends a finalize for a block before it is executed, validated and durably stored;
- never loses or falsely retires a healthy key.

Label everything else "follow-up". It is recorded and does not block merge. That includes cloned keys, rollback, lying storage, rotation details and test wording.

## Owner decisions (do not reopen)

- F1 is a time-boxed exception, closed before M5 (0004).
- Patch 4 stops the node on conflicting own votes at replay (0010).
- AR3 covers joint rollback, and restores are safe only through the wizard.
- Windows validators run under WSL2 (0008).
- Offline keys are standalone SLH-DSA (0009).
- There is no proof of possession and no own-key detection before M3.
- The consensus key signs votes and the validator handshake. Authority keys sign rotations only.
- The flush test does no device detection. It times syncs in the data directory itself.
- Rotation (R1–R4) is specified now and built in M3. In M2, a retired validator sits out until M3 or a reset.

## Check, for the remaining sections only

1. **J1–J4 and Patch 4:** are the replay guarantees Kestrel relies on stated accurately against the pinned code? Does Patch 4 close your round-2 blocker?
2. **D1–D4, X1–X3:** deterministic signing, the conflict table and canonical decoding.
3. **A1–A2:** restart assumptions and the flush test.
4. **K0–K6:**
   - Can any crash point retire a healthy key, or let a node vote twice?
   - Does retirement always complete, including when it is resumed by `rotate-key`?
5. **R1–R4 and H1–H2:** internally consistent, with nothing left that depends on restart.
6. **Leftovers:** any remaining reference to coordinated restart beyond the placeholder, or a rule that still depends on it.
7. **Tests:** does every remaining rule name a test? Does the finalize pass bar use the ordered trace?

## Output

Keep it under about 500 words.
1. Verdict: approve, approve with fixes, or reject. Reject only for a merge-blocking finding.
2. Findings table: severity | blocks merge (yes/no) | rule | issue | evidence | smallest fix.
3. Mark anything you cannot verify as "unverified".
