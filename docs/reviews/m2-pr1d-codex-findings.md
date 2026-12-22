# M2 PR 1d: Codex findings and responses

Round 1 of 1 (CLI and devnet budget). Output: `m2-pr1d-codex-r1-output.md`. Verdict: approve with fixes, no High.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | Medium | The no-faucet check used live state: account 65 funded after launch would pass, and offline nodes gave no refusal. | Yes. | **Fixed:** the faucet account must be in the genesis's funded accounts (`Chain::funded`, from the genesis file read once), checked before connecting. |
| 2 | Medium | No explicit recipient check on the proved receipt (H2). | Yes. | **Fixed:** `pay` checks the receipt's recipient and amount before it saves the receipt or shows `✔`, for `send` and the faucet alike. |
| 3 | Medium | The smoke step used a funded wallet and checked substrings only. | Yes. | **Fixed:** an empty wallet (BIP-39's "letter advice" vector), so the payment creates its account. It checks the amount, an exact balance of 7 KSTL, and the faucet's transaction in `history --json`. The local smoke passed. |
| 4 | Low | The race and pending wording is `send`'s ("this wallet"), not the faucet's; there is no `kestrel balance` hint. | Yes. | **Not changed:** the lines are true for the faucet's payment too (H3, P3), and D7 says to run `kestrel balance` and try again. Deferred to the next output-style pass. |
| 5 | Low | The history footer said payments to this wallet are not listed, beside a listed faucet receipt. | Yes. | **Fixed:** "Payments others sent to this wallet are not listed yet". |
