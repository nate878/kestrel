# M1 PR 10e: Codex findings and responses

Round 1 of 1. Output: `m1-pr10e-codex-r1-output.md`. Verdict: reject, 3 Highs. All fixed; no further round (budget used).

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | `status` showed newly accepted anchors without committing them; the home screen skipped the commit without a wallet (W2). | Yes. | **Fixed:** `settle` commits the newest accepted anchor (and a wallet's balance) before either command shows anything, with or without a wallet. |
| 2 | High | The home screen turned alarms, budget stops, storage failures and the lock refusal into exit 0. | Yes. | **Fixed:** only a build with no chain (no `devnet` feature) shows the home screen without one; in a devnet build every error propagates through `finish`. |
| 3 | High | Two certified replies at one height with different digests could both show verified (C5). | Yes: each reply was checked against the stored anchor only. | **Fixed:** the survey stops with C5's alarm when two verified replies at one height differ. |
| 4 | Medium | A silent first node could use the home screen's whole 1.5 s. | Yes. | **Fixed:** each node gets an equal share of the budget (at least 300 ms). |
| 5 | Medium | The zero account without a wallet; home ignored `--node`; `status --node 3` showed node 0. | Partly. | **Fixed:** `Chain::numbers` keeps each node's devnet number; home takes `--node`. **Answered:** the all-zero account's absence proof proves the header as well as the genesis's first account would. |
| 6 | Medium | Failure and freshness labels: all-bad shown as offline; no P2 mark; future times as "now". | Yes. | **Fixed:** no verified node and any bad data is P1's error (exit 2); silence alone is "offline"; P2's mark is shown; a future block shows "N s ahead". |
| 7 | Medium | Diagnostics: X1d's notice took stdout's label before the home title; home dropped the lock before rendering. | Yes. | **Fixed:** the home screen routes X1d's notice to stderr; both commands render while the lock is held; X1e names `status` and the home screen. |
| 8 | Simplify | Derive the home menu from the help list; one label path. | Partly. | **Partly applied:** `home_menu_names_real_commands` ties the menu to `help::GROUPS` (the menu is a shorter pick, so it is not derived). |
