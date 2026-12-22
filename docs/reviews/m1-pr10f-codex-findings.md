# M1 PR 10f: Codex findings and responses

Round 1 of 1. Output: `m1-pr10f-codex-r1-output.md`. Verdict: approve with fixes, 1 High. All fixed; no further round (budget used).

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | The arrow-key choice started on Yes: a bare Enter could send, skip the word check or accept no passphrase. | Yes (dialoguer `select.rs`: Enter takes the current item). | **Fixed:** no item is chosen until an arrow key chooses one (dialoguer's default, `!0`: Enter alone does nothing), and Escape is no (`interact_on_opt`). Checked through a pseudo-terminal: Enter, Enter, Escape at `Send?` → `✗ Nothing was sent.` |
| 2 | Medium | A script's `maybe` then `y` now sent; before, the first unclear line stopped. | Yes. | **Fixed:** `send` uses `choose_once`: a line that is not y or n is a no (checked: `maybe` → `Nothing was sent.`). Wallet prompts keep asking again. |
| 3 | Medium | Guided `send --json` wrote the confirmation to stdout. | Yes. | **Fixed:** with `--json` the confirmation and blank line go to stderr; stdout holds only the object (checked). |
| 4 | Medium | `send <address>` alone read the address as an amount; stderr redirected disabled guidance. | Yes. | **Fixed:** one `k1…` argument is the address (then only the amount is asked); with stdin a terminal but stderr not, the questions are asked as lines on the terminal, each checked and asked again (checked). |
| 5 | Low | The wizard lacked "Checked". | Yes. | **Fixed:** `✔ 1/3 Words written down`, `✔ 2/3 Words checked` (or `Check skipped`), `✔ 3/3 Saved`. |
