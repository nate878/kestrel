# M2 PR 1d: Codex round 1 output (verbatim)

**Verdict: approve with fixes.**

| Severity | File:line · rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [send.rs:188](/home/nate/kestrel-wt/review/crates/cli/src/send.rs:188) · D7 | The old-devnet check uses live state. | An old devnet can acquire account 65 through a transfer and then pass this check. If its nodes are offline, the command cannot produce the specified refusal. | Check account 65 against the selected, validated genesis before connecting. |
| Medium | [send.rs:282](/home/nate/kestrel-wt/review/crates/cli/src/send.rs:282) · H2 | Faucet success lacks an explicit recipient check. | The proof lookup matches the signed transaction ID, and success checks status and type. Execution derives the receipt recipient from the transaction, but the CLI never checks that the proved receipt names this wallet, as H2 requires for a received payment. | Check the faucet receipt’s recipient before saving it and reporting success. |
| Medium | [devnet-smoke.sh:76](/home/nate/kestrel-wt/review/scripts/devnet-smoke.sh:76) · D7 | Smoke covers a funded recipient and leaves receipt persistence untested. | The restored phrase already has 5 KSTL. The step checks a `finalized` substring and a balance substring. It does not exercise account creation or reopen the saved receipt. | Use a fresh address in the imported home, assert exact JSON values and command success, and match the faucet transaction ID to a verified `received` entry in `history --json`. |
| Low | [send.rs:342](/home/nate/kestrel-wt/review/crates/cli/src/send.rs:342) · D7, H3, P3 | Faucet contention and pending messages are incomplete. | The pre-submit race says “this wallet” and “Try again,” although account 65 lost the race. The post-submit nonce advance gives the H3 line without D7’s balance guidance. The terminal spinner omits P3’s `Sent, waiting for proof` text. | Use faucet-specific race wording, add the `kestrel balance` instruction on faucet contention, and use P3’s pending text while preserving `send`’s existing output. |
| Low | [account.rs:422](/home/nate/kestrel-wt/review/crates/cli/src/account.rs:422) · H2 | The history footer contradicts the new faucet entry. | The saved faucet receipt renders as `✔ Received`, followed by “Payments to this wallet are not listed yet.” | Say that history shows saved receipts. |

The `send` extraction preserves the prompts, JSON stream routing, fee and balance checks, W2 commit order, receipt saving, and existing P3/H3 output. The faucet reads the clear wallet address without unlocking it. It stores chain-wide anchors and the payment receipt, and leaves the wallet’s cached balance untouched. T1 can rebroadcast the same signed bytes. Each invocation builds one transaction at one nonce, so it can make at most one payment.

Genesis still derives and sorts the accounts deterministically. The load client retains its independent range of 1–64. Fresh devnets still use fresh validator keys and an initialization timestamp.

**Missing tests.** Cover an old genesis with account 65 funded after launch, a passphrase-protected recipient wallet, two faucet calls racing on one nonce, and a missing, mismatched, or unsavable receipt producing no verified success. Extend smoke with the empty-wallet and saved-receipt checks above.

**Could not verify.** `bash -n` and `git diff --check` passed. The read-only review did not run Cargo tests, Clippy, or the live smoke suite.
