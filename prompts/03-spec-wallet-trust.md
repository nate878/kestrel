# Task 3: spec for wallet trust (validator-set handoff, checkpoints, freshness and history)

Use the kestrel-dev skill (spec work). Write no code.

**Task:** write `docs/spec/wallet-trust.md` using `docs/templates/spec.md`, plus decision records for real choices.

**Why:** the self-verifying wallet is Kestrel's standout feature. This spec decides the formats that let a wallet trust nothing but certificates and three owner keys.

**Read first:**
- the design's sections Addresses and the wallet, Storage, Sync after pruning, Trust anchors and Coordinated restart;
- `docs/spec/signer.md` (approved or in review);
- Commonware's certificate and QMDB proof code at `2a4fd93`.

**Cite file and line for every claim about Commonware.**

## The spec must define

1. **Trust anchors:** the release key, its backup and the checkpoint key. For each: its signature context, precedence and revocation, and what the wallet pins in its binary.
2. **Checkpoint format and schedule.** A checkpoint is issued every 3 days and signed by the checkpoint key. Define its trust window, measured from the checkpoint's certified time with margins for evidence delay and clock error. The wallet keeps the highest checkpoint it has accepted and never goes backwards.
3. **The terminal epoch header.** It commits the next epoch number, the ordered keys, the integer effective weights and the activation boundary. Define exactly how the wallet verifies succession and catches up, fetching one header and certificate per missed epoch.
4. **The three wallet promises** (authenticity, freshness, history), what the CLI shows when each one fails, and the freshness threshold.
5. **Proof formats, independent of QMDB's disk layout:**
   - balance proofs, including proof that an account does not exist;
   - receipt proofs: the receipt, its Merkle branch, and header ancestry back to a checkpoint;
   - the self-contained proof the wallet saves before it reports a payment as verified.
6. **Retention.** What validators keep so that proofs up to 7 days old stay obtainable after signatures are pruned. State that a phrase-only restore gets back 7 days of history, not more.
7. **Coordinated restart.** How a wallet moves to a fresh chain ID through the release-key-signed genesis, and when it warns instead.
8. **Sizes** at 7 and 20 validators: the validator set, a certificate, catching up one day, and each proof type.
9. **Test plan** (spike S4):
   - from a checkpoint up to 6 days old, prove a balance using under 1 MB;
   - verify a 6-day-old receipt after one-hour signature pruning;
   - reject a forged set handoff;
   - reject a stale checkpoint.

## Done when

- The spec is complete per the template.
- Open questions are listed for the owner.
- `prompts/codex-review.md` is filled in spec mode.
- `docs/STATUS.md` is updated.

Stop there.
