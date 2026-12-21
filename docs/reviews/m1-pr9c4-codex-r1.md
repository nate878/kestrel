You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 1 of 1 (owner: one round). M1 PR 9c-4: the wallet's look and an optional passphrase. Decision 0054, "Owner decisions on the wallet's look and passphrase (2026-12-16, 9c-4)". Spec: `docs/spec/wallet-trust.md` W4 and X1e; `docs/spec/crypto.md` K5 and Z1.

**Review** `git diff origin/m1/pr9c3-wallet-commands...HEAD`. The base branch is reviewed separately; ignore its changes.

## Check
1. **Keys at rest (`crates/wallet/src/keys.rs`).** The unsealed record (version 0x02, 143 bytes) and the sealed one (0x01, 175 bytes): exact decoding by version and length, with no disk-reachable panic; a passphrase given for an unsealed record, or none for a sealed one, refused; the clear address still checked against the seeds. Can a damaged or swapped record make the wallet open the wrong seeds or skip the passphrase on a sealed wallet?
2. **The flows (`crates/cli/src/wallet.rs`, `send.rs`).** A devnet build never asks a passphrase and skips the word check; a release build warns on an empty passphrase and keeps the word check unless skipped. Re-asking loops: can any loop spin forever without input (EOF on stdin, a closed terminal)? Is a create ever discarded after its words were shown, other than a wrong word or the end of the input? Does `send` ask a passphrase only for a sealed wallet?
3. **Secrets (Z1).** Do the words, the passphrase or the seeds reach a non-zeroizing copy in Kestrel's own code, stdout, `--json`, an error or a log? The word grid (`ui::write_words`) must write straight to the terminal.
4. **Output (`crates/cli/src/ui.rs`, `output.rs`, `main.rs`).** Colour only on a terminal and never with `NO_COLOR` or into a pipe; `--json` output unchanged (stdout one object; the `DEVNET` line in a devnet build); X1e's header on every text stream. Any panic from width arithmetic or slicing (narrow terminals, empty text, non-ASCII)? The `TIOCGWINSZ` `unsafe` block.
5. **Tests.** Does each prove its rule (fail with the rule removed)? `no_passphrase_wallet_opens_without_one`, `empty_passphrase_warns_then_unsealed`, `skip_check_asks_no_word`, `restore_refuses_existing_and_mismatch`, `unclear_answer_asks_again`, the `ui` tests.

## Rules
- Verify against the code, the spec and pinned Commonware. Mark anything you cannot verify as "unverified".
- Do not reopen the owner's decisions (an optional passphrase; unsealed devnet wallets; skipping the check in devnet builds; the look).

## Output
Keep it under about 500 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
