# Codex re-review: signer spec fixes (PR #4)

You rejected PR #4 at `33ac5ba`. Your findings are in `prompts/reviews/signer-spec-codex-findings.md`. Review only the changes made in response.

**Attach:**
- `CLAUDE.md`;
- `prompts/reviews/signer-spec-codex-findings.md`;
- `docs/spec/signer.md`;
- `docs/spec/consensus.md`;
- decisions `0003`, `0004`, `0005`, `0007`, `0008` and `0009`;
- the diff from `git diff 33ac5ba..HEAD`.

Commonware is pinned at `2a4fd93`. Treat `CLAUDE.md`'s hard rules as fixed.

**Owner decisions (do not reopen unless one breaks a hard rule):**
- Your two blockers are settled this way:
  - offline keys are standalone SLH-DSA, and the composite rule now covers consensus, transaction and network-identity signatures only (0009, hard-rule change approved);
  - single-section journal damage is open finding F1, a time-boxed exception that must close before M5 (0004).
- Windows validators run under WSL2 (0008).
- Restart reports are signed by the authority key under `authority-restart-report`, so the consensus key signs votes only (0007).
- There is no proof of possession and no own-key double-vote detection before M3. Both are reassessed before M5.

**Check each finding is closed:**
1. **K0, K1, K3:** the handoff is durable before an epoch's engine starts. Same-epoch, non-empty journal rollback is the explicit gap AR3. Can any crash point retire a healthy key, or let a node re-enter an epoch it left?
2. **K1 steps 2 and 4, K6, C6:** "no vote yet", atomic rebinding on adoption, the full chain ID in journal names, and old-chain refusal without retirement. Can a carried-over key sign before it is bound to the successor?
3. **C2–C3:** reports authenticated by the authority-key signature; only frozen committee members counted, each once; certificates verified from the release-pinned checkpoint; at most 1 MiB and 8 handoff records, both checked before the expensive work.
4. **C4–C5:** at most one rotation per validator, applied sequentially in `validator` order through R1/R2 by the owner and by every importer, with predecessor linkage checked.
5. **A2:** a Linux-only flush test (also inside WSL2), with the write-cache property check removed. The owner deliberately does not resolve stacked block devices: the flush-latency test times syncs on the data folder itself.
6. **J2, J3, J4, D4:**
   - replay guarantees as stated: nullify retries are not journaled, and conflicting notarizes or finalizes are not checked on replay;
   - the conflict table keyed by view slot and (kind, subject), with kind bytes from `types.rs:227-242`;
   - canonical Ed25519 point decoding and canonical ML-DSA decoding.
7. **K5:** interrupted retirement resumes on start and before `rotate-key`.
8. **Tests:** T13–T15 and the T7 additions cover your missing-tests list, including the pass bar "no finalize before execution and durable storage". Does every rule name a test?
9. **Citations:** spot-check the corrected ones.
10. **Conflicting own votes on replay (question for you).** Commonware's replay only warns when the journal holds two different own notarizes for one view (`consensus/src/simplex/actors/voter/slot.rs:105-118`). It does not compare a replayed finalize with an earlier one (`round.rs:833-845`). The voter never writes such a pair (X1, X2), so J4 treats it as outside the journal's integrity model. Should Kestrel treat it as corruption and stop the node, which would mean a pre-engine check or an upstream change? Or is it harmless, because the restored round already refuses to sign again? Give a recommendation with evidence.

## Output

Keep it under about 500 words.
1. Verdict: approve, approve with fixes, or reject.
2. Findings table: severity | rule | issue | evidence | smallest fix. Only for the items above or for new problems the fixes introduce.
3. Mark anything you cannot verify as "unverified".
