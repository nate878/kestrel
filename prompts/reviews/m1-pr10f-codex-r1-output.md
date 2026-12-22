# M1 PR 10f: Codex round 1 output (verbatim)

**Verdict: approve with fixes.** The default terminal selection can authorize a payment, skip the recovery-word check, or accept an unsealed wallet with a bare Enter. Fix that before merging.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [wallet.rs:168](/home/nate/kestrel-wt/review/crates/cli/src/wallet.rs:168) | Terminal prompts default to Yes for consequential actions. | `.default(0)` selects Yes. Pinned dialoguer 0.12.1 `select.rs:279` accepts Enter or Space on the current selection. That can sign and submit a payment, skip the word check, or accept an empty passphrase. | Remove the initial selection so Yes requires deliberate input. Use the optional selection API so Escape cancels. |
| Medium | [send.rs:180](/home/nate/kestrel-wt/review/crates/cli/src/send.rs:180) | Scripted send can approve after an invalid confirmation line. | Previously the first invalid line aborted. The shared prompt retries, so `maybe` followed by `y` now authorizes the transfer. | Keep the one-line, fail-closed behavior for scripted send. Preserve wallet prompts’ existing retry behavior. |
| Medium | [send.rs:168](/home/nate/kestrel-wt/review/crates/cli/src/send.rs:168), P-3 and X1e | Guided `send --json` writes human-readable output to stdout. | The new guided branch writes a blank line, then uses the pre-existing unconditional stdout confirmation. A successful run therefore emits text before the JSON object. | Write the blank line and confirmation to the prompt terminal or labelled stderr in JSON mode. |
| Medium | [main.rs:58](/home/nate/kestrel-wt/review/crates/cli/src/main.rs:58), [wallet.rs:119](/home/nate/kestrel-wt/review/crates/cli/src/wallet.rs:119) | Two terminal cases fall outside the requested guidance. | Linux PTY checks reproduced both. `send <valid-address>` asks for To, then rejects the original address as an amount. Redirecting stderr disables guidance even when stdin and `/dev/tty` are available. | Recognize an address-only invocation before prompting. Use the controlling terminal for guided prompts when stderr is redirected. |
| Low | [wallet.rs:338](/home/nate/kestrel-wt/review/crates/cli/src/wallet.rs:338), Task 6 | The wizard omits its specified `✔ 2/3 Checked` step. | Step 2 reports recovery and passphrase choices only. | Report the word-check outcome at step 2, with distinct wording when the check was skipped. |

I traced S1, P1 and W2 against the pinned Commonware source at `2a4fd93`. Send still verifies and commits the receipt before reporting finality, and history re-verifies saved proofs before rendering. Dialoguer handles public inputs only. Passphrases and recovery-word answers still use the existing hidden, zeroizing path. The diff leaves consensus voting, quorum, signature formats, execution and network decoding untouched.

**Missing tests**

- PTY confirmation for send, skip-check and the empty-passphrase warning. Bare Enter and Escape must never authorize Yes.
- Scripted send with `y`, `n`, EOF and `maybe\n y\n`, asserting whether a transaction is submitted.
- Guided send with an invalid address followed by a valid one, address-only input and redirected stderr. Assert that validation precedes wallet or network access. The existing offline-address test calls the parser directly.
- Successful guided `--json` with stdout captured separately. Assert one object after the DEVNET label where applicable, and check `NO_COLOR` through confirmation and finality.

**Anything to simplify**

- Parse a supplied address once, before opening the terminal, and pass the decoded address into the guided flow.

**Unverified:** A fresh CLI test run was blocked by the read-only filesystem. Live finality and spinner behavior, WSL2 behavior, and the PR’s before-and-after transcripts were unverified. Native Windows CI excludes this CLI.
