# Codex review: wallet-trust spec, PR #7

## Round 1 (at `5ec255a`): reject

Codex's verbatim output was not available to Claude; it was not posted on the pull request. This record is the owner's summary of the findings and the owner's instructions, saved on 2026-12-08. Paste the verbatim review below this section to complete the record.

### High

- **Payment verification.** Nonce advancement is not proof that a given payment landed. Move recent receipt proofs (transaction and receipt inclusion in a certified block) into M2, so that M2's "sent ✓" and "received ✓" mean a verified receipt. Old receipts through `history_root` stay M4–M5. Nonce advancement alone is reported as "included, unconfirmed", never as verified.
- **Trust window.** The 154 h window rests on an unstated accountability invariant. Make it conditional on the M3 staking spec's invariant (cross-view fork evidence, evidence inclusion, historical stake liability) plus validator timestamp error, and gate M3 checkpoints on it. Log open finding F2 (cross-view fork evidence), which must close before M5.
- **C4 and decision 0013.** A usable anchor must never be overridden. Unavailable catch-up data is reported, not used to jump to a checkpoint.
- **E2–E4.** Define one anchor-acceptance predicate, reused by checkpoints and catch-up: canonical epoch mapping, terminal boundary checks and monotonic anchors.
- **A3–A4.** The threat model for a compromised release key is wrong: R can install an attacker's checkpoint key. Define what revocation does to trust already established.

### Medium and low

- Conflict detection must run before monotonic filtering (C2, C5).
- Revocation state must survive chain resets. Define binary key precedence (A5, X1).
- Use one durable commit point for the trust state, the trust log and saved proofs, with crash recovery.
- Add per-command byte, verification and time budgets, and a fuzz target for the certificate decoder.
- Fix the signer spec's proposal payload to the 100-byte coding commitment.
- Fix a canonical QMDB operation order, and add S4 root-equivalence tests.
- RT6 wording: "available, individually verified receipts".
- Citation fixes.
- Derive maximum sizes from Commonware's `max_encode_size` functions.
- Add Codex's missing tests.

### Owner answers to the spec's open questions

1. Deferred to the M3 staking spec, tracked as open finding F2.
2. The Windows wallet runs under WSL2 for now. Draft upstream issue 4 to split QMDB proof verification from the runtime.
3. The constants are testnet defaults.
4. Epochs are a fixed block count of about 1 day; the exact number is set in M3.
5. Accepted, but the wallet warns if the listed receipts don't sum to the proven balance change.
6. A note for the execution spec: store account keys apart from the balance leaf.

### Also requested

Add `docs/design/` to the owner-merge list in `CLAUDE.md` and the kestrel-dev skill.

### Re-review rule

Only Blocker or High findings where the wallet could show false data as verified block merge.
