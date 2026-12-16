You are reviewing a spec change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** spec, round 2 of 2 (the last). Round 1 rejected with a High on network D2's order; its findings and fixes are in `prompts/reviews/m1-pr9b1-codex-findings.md`. Check that each fix holds, and look for anything new. M1 PR 9b-1: the devnet's interim transport and the composite identity. Decision 0054, D-2 and D-3: the owner approved classical X25519 on loopback devnets only, until S3, as a dated exception to the Transport hard rule, and its line in `CLAUDE.md`. Plan: `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md`, 9b-1 and 9b-2.

**Review** `git diff origin/m1/pr9a-signer-provisioning...HEAD -- docs/spec CLAUDE.md`.

## Check
1. **Do the pinned v2026.11.0 facts support B1 as written?** Check that:
   - `lookup::Config { handshake: U, namespace }` exists;
   - `Cups<Sake<S>, ChaCha20Poly1305>` exists, with `Sake { signer, synchrony_bound, max_handshake_age, version }`;
   - the namespace path is `union(namespace, STREAM_SUFFIX)`;
   - SAKE calls `Signer::sign` and `Verifier::verify` with the arguments I1 assumes.
   I1–I3 cite CW-main lines; are they still true at the pin?
2. **I2's `Random` line:** CW requires `Signer: Random`. Is it true that CW calls `random` and `from_seed` only in tests? Is "a fresh key whose signatures verify nowhere while the process chain is unset" safe and sufficient?
3. **B2's namespace separation from S3:** does it hold under SAKE V1?
4. **Network D2's new ordering** (K1 before either network, because the handshake signs with the consensus key):
   - Is it needed?
   - Is it consistent with signer K1, AP6, and the syncing start (decision 0053, D-5), whose resolver runs before the store exists?
   - Does any rule still say K1 runs after the stores open?
5. **The hard-rule exception:** is it stated exactly once, dated, scoped to loopback devnets, with an end condition (`CLAUDE.md`, handshake B1–B3, network D4, O-N1)? Does anything else claim the devnet waits for S3?
6. **Lean spec:** each rule is 1–2 lines plus its test. Is anything redundant?

## Rules
- Verify against the repository and the pinned Commonware source. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054's approved choices.

## Output
Keep it under about 400 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | spec:line | issue | evidence | smallest fix.
