# M1 PR 9c-4: Codex round 1 output

Prompt: `m1-pr9c4-codex-r1.md`, at commit 375e931. Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run, read-only sandbox). Output, verbatim:

**Verdict: reject.** The new unsealed record leaves seed bytes in a plain `Vec<u8>`, violating Z1.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [keys.rs](/home/nate/kestrel-wt/pr9c4/crates/wallet/src/keys.rs:166) | Unsealed seeds survive buffer drop | `stage` copies both seeds into a plain `Vec<u8>`. The vector can drop on address derivation failure, and pinned Commonware Metadata retains the same value type on save and load. | Use a zeroizing Metadata value with the same bounded encoding. |
| Medium | [wallet.rs](/home/nate/kestrel-wt/pr9c4/crates/cli/src/wallet.rs:145) | Scripted restore starts stderr without the X1e label | `section` writes to raw stderr before the first labelled prompt. Clearing the create screen also prints the text header directly under `--json`. | Use labelled stderr for script output and the mode-aware header after clearing. |
| Medium | [main.rs](/home/nate/kestrel-wt/pr9c4/crates/cli/src/main.rs:78) | Help and parse errors lose JSON-mode labelling | The early return precedes `set_json`. Existing binaries reproduced text headers for `--json --help` and `--json sned` in both builds. | Preserve the requested output mode on early exits. |
| Medium | [send.rs](/home/nate/kestrel-wt/pr9c4/crates/cli/src/send.rs:78) | Devnet `send` can ask for a passphrase | Both builds use the same wallet path. A release-created sealed wallet reaches the devnet prompt. The changed confirmation also writes styled prose to JSON stdout, where the base already wrote plain prose. | Refuse sealed wallets in devnet before prompting. Route JSON-mode confirmation to the prompt stream. |
| Medium | [wallet.rs](/home/nate/kestrel-wt/pr9c4/crates/cli/src/wallet.rs:347) | Create can abort after showing words | Quiz entropy is fallible after display. Optional recovery entropy and saving can also fail after the spending words were shown. | Draw quiz and recovery entropy up front. For save errors, report whether the record committed and how to recover. |
| Low | [wallet_tests.rs](/home/nate/kestrel-wt/pr9c4/crates/cli/src/wallet_tests.rs:343), [ui_tests.rs](/home/nate/kestrel-wt/pr9c4/crates/cli/src/ui_tests.rs:44) | Tests miss parts of their stated rules | Skip can pass if the prompt disappears and the check is always bypassed. Existing-wallet refusal can pass via the storage guard. Simulated EOF bypasses `read_line_raw`. UI snapshots allow buffered word copies and force `Ink` without testing stream policy. | Assert prompt counts, test real EOF and saved state, and exercise colour through a PTY and a pipe. |

W4/K5 decoding checks both lengths and passphrase modes. Commonware authenticates sealed records, and the address check catches a record-only swap. Replacing both entries with a consistent wallet is indistinguishable under W4. Kestrel’s decoder has no disk-reachable slicing panic. Pinned Metadata retains its upstream version-overflow panic for crafted CRC-valid metadata.

The retry loops stop on input errors. The word grid writes borrowed words directly. I found no reachable UI arithmetic or slicing panic, and the `TIOCGWINSZ` pointer is valid. The no-passphrase and empty-passphrase tests exercise their core branches. Full test execution, PTY hangup behaviour, and mutation results are **unverified**.
