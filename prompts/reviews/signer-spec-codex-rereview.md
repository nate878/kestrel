# Codex re-review: signer spec fixes (PR #4)

You rejected the first version of PR #4. Review only the changes made in response. Attach:
- `CLAUDE.md`;
- `docs/spec/signer.md`;
- `docs/spec/consensus.md`;
- decisions `0004`, `0005`, `0007`, `0008` and `0009`;
- the diff from `git diff 33ac5ba..HEAD`.

Commonware is pinned at `2a4fd93`. Treat `CLAUDE.md`'s hard rules as fixed.

**Owner decisions (do not reopen unless one breaks a hard rule):**
- Windows validators run under WSL2 (0008).
- Offline keys are standalone SLH-DSA, and the composite rule covers consensus, transaction and network-identity signatures (0009).
- Single-section journal damage is open finding F1, a time-boxed exception that must close before M5 (0004).
- No proof of possession; no own-key double-vote detection before M3.

**Check that each fix is correct and complete:**
1. **K1, K3, K6 and C6:** BINDING with a "no vote yet" state, atomic rebinding on successor adoption, and the full chain ID in journal names. Can a carried-over or new key vote in epoch 0, or any epoch, without K1's missing-journal check applying?
2. **K0:** the handoff is durable before an epoch's engine starts. Can any crash point make K1 step 5 retire a key falsely, or let a node re-enter an epoch it left?
3. **K5:** interrupted retirement resumes on start. Is there a crash point that leaves a usable KEY after a retirement trigger?
4. **C2–C4:** reports are signed (new role `authority-restart-report`), counted once, at most 1 MiB, and checked before parsing. Restart rotations go through R1/R2, including the ever-registered check.
5. **D4:** one conflict table, keyed by vote kind byte, with canonical decoding. Does it match Commonware's batcher evidence and blocking (`batcher/round.rs:262-344`)?
6. **A2:** a Linux-only flush test (also inside WSL2), with the write-cache property check removed.
7. **Accepted gaps:** AR3 (same-epoch rollback) and AR4 (journal loss between the first vote and the BINDING write) are stated accurately.
8. **Citations:** every `CW path:line` you flagged is now correct. Spot-check the rest.
9. **Tests:** does every rule, including the new K0, K5 resume, C2 report checks and C6, name a test, and does the test table cover them (T1–T12)?

## Output

Keep it under about 500 words.
1. Verdict: approve, approve with fixes, or reject.
2. Findings table: severity | rule | issue | evidence | smallest fix. Only for the items above or for new problems the fixes introduce.
3. Mark anything you cannot verify as "unverified".
