# Codex findings: S4 PR 4c2, retention bounds

## Round 1

Reviewer: Codex CLI, read-only, on `s4/retention-bounds` at `9ea2272`, in diff mode over `origin/s4/sync-activate...HEAD`, with the prompt in `s4-pr4c2-retention-codex.md`. The review, verbatim:

> **Verdict: request changes.** The cap arithmetic is correct, including at `u64::MAX`. Pruning uses the raised `b` for both stores. When `b` is past the tip, the report correctly returns the supplied `b` with `capped = false`, while pruning preserves the tip.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | `state/config.rs:69`, Q1 | The ID omits the logical page sizes used by the archive index, WAL, history journal, and state log. | Commonware places a 12-byte CRC record after each logical page. Changing `PAGE_SIZE` changes disk offsets without changing the ID. Commonware warns that a mismatched reopen can truncate data. | Encode the three `PAGE_SIZE` constants, or share and encode one format constant. Regenerate the vector. |
> | Medium | R3, Y5 | The same-tip availability guarantee needs a monotonic retention boundary. | With a fixed certified-time window, `b` advances monotonically and rounding down preserves `[b, X]`. When the window expands from RT0 to RT1, a previously pruned node cannot supply the newly required prefix. | State the monotonicity requirement and define how window expansion restores coverage before the guarantee applies. |
> | Low | R3, Limits, RT1 | The physical bounds and alarm wording overstate what the cap guarantees. | After successful M2 pruning, the period-aligned cutoff gives at most 68 sections and 136 section files, plus archive metadata. Pruning lag can increase the count. Capping a 7-day-plus-1-hour window can still leave more than seven days. | Qualify the file count and describe the alarm as shortening the configured window. |
>
> G4, archive reuse, `put_all`, and proof serving use heights and actual entries, so they work with the larger sections and mid-section floors. Commonware counts populated positions when pruning. Y5’s 512 KiB prefix allowance is correct. Write buffers are per writer, with lazy value-buffer allocation and partial index pages contributing to per-file cost.
>
> The new tests check their stated behavior. Ignoring the cap would fail `prune_retained_applies_the_cap` on the report and both pruning boundaries. I independently reproduced the checked-in ID and checked the diff for whitespace errors. The Rust tests were reviewed statically.
>
> **Missing tests**
>
> - Change each page-size field and verify Q1 rejects the old ID before opening the affected store.
> - Assert the returned `Retention` in the existing past-tip prune test.

### Responses

- **High, page sizes missing from the ID: confirmed, fixed.**
  - CW's paged journals write a checksum record after each logical page, so the page size moves data on disk.
  - The ID now encodes three page sizes: the WAL's and archive index's (`store::PAGE_SIZE`), the history's, and the state log's.
  - It also encodes the compression (none), since that changes the bytes written too.
  - `qmdb_config_pinned` mutates all four and failed before they were encoded (red commit). The genesis vector's ID is regenerated.
  - Q1's existing `config_id_mismatch_refuses_open` covers the refusal before any store opens. Every field reaches it through the same ID comparison, so no test per field.
- **Medium, the honest-node guarantee needs a non-decreasing b: confirmed, specified.**
  - R3 now states the requirement: a fixed window over increasing header timestamps gives it.
  - A widened window (RT0's hour to RT1's 7 days, from M4) phases in. From its activation height A, b is the larger of the new window's start and the old rule's b at A, so no node is asked for blocks it already pruned.
  - Wallet-trust RT1 refers to the phase-in.
  - There is no code for this yet: the retention rule itself is the node runtime's (M1, M4).
- **Low, overstated bounds and alarm wording: fixed.**
  - The file count holds once each period's prune has run, and counts section files besides the archive's metadata.
  - The alarm says the node may keep less than the window asks.
  - RT1 says b is raised and a request below b may be answered `expired`.
- **Missing tests:**
  - The page-size and compression mutations are in `qmdb_config_pinned`.
  - `archive_pruned_at_retention_boundary` now checks the `Retention` report for a b past the tip.
