You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 3 of 3, the last (safety code: wallet keys at rest). M1 PR 9c-2, plan `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md` Task 11; decision 0054 D-5 (PBKDF2-HMAC-SHA512 with at least 210,000 iterations, `PASSPHRASE_ITERATIONS`; CW's `ChaCha20Poly1305` under a fresh key per write; a wrong passphrase refused; a record that fails to decode is corruption) and D-6 (`rpassword`). Spec: `docs/spec/crypto.md` K1–K5 and Z1; `docs/spec/wallet-trust.md` W4.

**Review** `git diff origin/m1/pr9c1-wallet-trust...HEAD`. The base branch is reviewed separately; ignore its changes.

Rounds 1 and 2 rejected (round 2 a process-rule-3 stop on the record's durability). The rulings, including the owner's acceptance of option 1, are in `prompts/reviews/m1-pr9c2-codex-findings.md`. Do not reopen option 1.

## Check
0. **Round 1's fixes first:** do the two syncs make every single-copy damage recoverable and both-copy damage corruption, with no path where create replaces a wallet? Is `read_line_raw` free of retained copies, and is every secret answer read hidden? Do standard input's use for scripts, the strict y or n and the directory check hold? Are the two answered points (CW's duplicate-key decode; non-Linux parent syncs) sound?
1. **The record (`crates/wallet/src/keys.rs`).** Is the key derivation exactly K5 with the pinned count? Is CW's cipher keyed soundly (`Cipher::random(transcript.noise(..))`, as CW's CUPS does; a fresh salt per write, so the counter nonce at zero never repeats under one key)? Is the associated data right? Does `open` decode exactly (length, magic, version, one key), with no disk-reachable panic? Is "a damaged ciphertext reads as a wrong passphrase" acceptable, given CW Metadata's own checksum?
2. **Durability and replacement.** Is the Metadata sync the only commit point? Can a create ever replace or half-write an existing wallet, including two creates racing (CW storage's directory hold)?
3. **Secrets (Z1).** Are the seeds, the passphrase, the phrases, the answers and the plaintext kept in zeroizing containers on every path in Kestrel's own code? Does anything format or print them? Could the words reach stdout, `--json`, an error message or a log (`crates/cli/src/wallet.rs`)?
4. **The CLI flows.** `create` needs a terminal and refuses without one; `restore` reads from the terminal or, in a script, standard input. Are the prompts, the three-word check and the refusals sound? Is `~/.kestrel/wallet` created owner-only before the runtime starts?
5. **Tests.** Does each test prove its rule (would it fail with the rule removed)? `restore_matches_kdf_vector`, `wrong_passphrase_refused`, `tampered_wallet_is_corrupt`, `create_interrupted_leaves_no_wallet`, `phrase_never_logged`, `passphrase_iterations_pinned`, `passphrase_key_matches_pbkdf2`.

## Rules
- Verify against the code, the spec and pinned Commonware. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054's approved choices (the KDF, the floor, the cipher, the new dependencies). The `DEVNET` labels and the devnet selector are 9c-3's.

## Output
Keep it under about 500 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
