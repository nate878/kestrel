# Codex re-review: wallet-trust spec after round 1 (PR #7)

Your round-1 review is saved verbatim in `prompts/reviews/wallet-trust-spec-codex-findings.md`. The spec has been revised to answer them.

**Attach:**
- `CLAUDE.md`;
- `prompts/reviews/wallet-trust-spec-codex-findings.md`;
- `docs/spec/wallet-trust.md`;
- decisions `0011`, `0014`, `0016`, `0017`, `0018` and `0019` (0012, 0013 and 0015 are superseded);
- `docs/spec/signer.md` (corrected payload, context layout, D4) and `docs/spec/consensus.md` (upstream issue draft 4);
- the diff from `git diff 5ec255a..HEAD`.

Commonware is pinned at `2a4fd93`. Treat `CLAUDE.md`'s hard rules as fixed.

## Merge rule

Only a Blocker or High finding where **the wallet could show false data as verified** blocks merge. That means a forged, stale-beyond-window or wrong-chain balance, receipt, payment status or validator set shown without an alarm or an unverified label, under the spec's stated assumptions. Label everything else "follow-up". It is recorded and does not block merge.

## Owner decisions (do not reopen)

- Formats are fixed now; the build is staged M2–M5 (0018). Recent receipt proofs are in M2, and a nonce advancing alone is never verified.
- The window and checkpoints are gated on the M3 staking accountability invariant. F2 closes before M5 (0016).
- `history_root` is a Commonware MMR in the header (0011). State scheme 1 wraps the QMDB root (0014).
- Trust updates with R's pre-signed revocation; origin tracking, the revoked set and `generation` (0017).
- The Windows wallet runs under WSL2 (0019).
- Epochs are a fixed block count of about one day, set in M3.
- History completeness is unproven, with the H5 warning.
- Constants are testnet defaults.

## Check

1. **E1–E5:** can any sequence of served data make E4 accept a header that the committee did not finalize, or move the anchor backwards?
2. **S1–S3, H1–H3:** can a balance, an absence, or "Sent ✓" or "Received ✓" be shown without the stated proof?
3. **C0–C6, A3–A6:** under the gate, can a compromised C or R, or a stale checkpoint, override a usable anchor, or survive revocation?
4. **W2–W3:** can a crash or corruption lead to something shown as verified that was not committed?
5. **X1, B1–B2:** wrong-chain data, and unbounded input or work.
6. **Citations:** any Commonware citation that does not support its claim.
7. **Missing tests:** does T1–T11 now cover your round-1 list?

## Output

Keep it under about 500 words.
1. Verdict: approve, approve with fixes, or reject. Reject only for a merge-blocking finding.
2. Findings table: severity | blocks merge (yes/no) | rule | issue | evidence | smallest fix.
3. Mark anything you cannot verify as "unverified".
