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

## Round 2

Reviewer: Codex CLI, read-only, on `s4/retention-bounds` at `c1fa116`, in diff mode over `9ea2272..HEAD`. The review, verbatim:

> **Verdict: request changes.** The page-size fix, Q1 test coverage, and past-tip assertion resolve their round-one findings. The regenerated ID matches. The alarm wording is fixed. Review was static against Commonware v2026.11.0.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | R3, RT1, Y5 | The phase-in is monotone once its activation floor is shared, but fresh sync cannot derive that floor as specified. | Y5 needs `b` before backfill. R3 gives no authenticated source for old `b(A)` or exact cutoff convention, and says seven days where RT1 says seven days plus one hour. | Pin a chain-wide activation height and authenticated floor available before backfill. Specify the inclusive cutoff and exact RT1 duration. |
> | Medium | R3, Y2 | The new phase-in can make handover fail at activation. | After a two-hour halt, old `b(A)=A`. The phase-in then selects `b=X.height` at activation, which history sync rejects as an empty range. | Support and test a one-block retained suffix. |
> | Medium | `state/config.rs:73–82`, Q1 | The ID omits archive/WAL decode bounds, and compression can drift from runtime configuration. | Tightening `HEADER_MAX`, `MAX_RECEIPTS`, or `MAX_CHANGES` can reject existing frames with the same ID. Three independent `None` literals back the `"none"` label. QMDB frontier/graft and CW metadata formats are version-pinned and expose no extra page or section setting. | Encode the shared bounds and derive the compression field from the runtime setting. |
> | Low | Limits, R3, RT1 | The physical bound still overclaims. | Rounding retains extra blocks. The 68-section calculation assumes M2’s period. An M3 period of 345,600 heights can span 70 sections after pruning. | Scope 68/136 to M2 after pruning, express the later bound using `L`, and call RT1’s cap logical. |

### Responses

- **Medium, the phase-in needs an authenticated floor before backfill: confirmed, taken out of this PR.**
  - Round 1's phase-in formula is removed from R3. It was M4's design, written too early, and it needed an input a syncing node does not have.
  - R3 keeps the requirement that the rule's b never decreases as the tip grows. A fixed window over increasing timestamps meets it.
  - Two questions go to the node's M1 work in STATUS: how a syncing node learns b at X before its backfill, since a window over timestamps needs headers below X; and how RT1's wider window phases in.
  - The durations now read "7 days plus 1 hour" throughout.
- **Medium, an empty range at activation: confirmed, fixed so it cannot arise.**
  - The empty range does not need the phase-in. RT0's one-hour window after a two-hour halt gives b = X.height too.
  - Rather than a history sync over an empty range, which CW's `init_sync` does not take, R3 now always keeps the tip's parent: `retention` lowers b to at most tip − 1, or 0 at genesis.
  - So a syncing node's range b … X.height − 1 is never empty, and every honest node at X holds it.
  - `Handover::begin` refuses b ≥ X.height above genesis before writing anything (`handover_refuses_steps_out_of_order`, for b = X and X + 1).
  - Existing pruning tests now expect the parent kept: `archive_pruned_to_the_tips_parent` (renamed), `archive_pruned_at_retention_boundary` and `repeated_pruning_bounds_history_pins`.
- **Medium, decode bounds and compression drift: fixed.**
  - The ID encodes the archive's and WAL's codec bounds: header length (minimum and maximum), receipts per block and changes per block. The value bounds were already in it.
  - One `COMPRESSION` constant now configures the state log, the archive and the WAL. The ID encodes whether it is on, which is what CW requires to stay fixed; CW lets the level change.
  - `qmdb_config_pinned` mutates all five, and the genesis vector is regenerated.
- **Low, the physical bound overclaims: fixed.**
  - The 68-section, 136-file count is scoped to M2. From M3 it is ⌈(`SPAN_MAX` + L − 1) / 65,536⌉ + 1 sections.
  - RT1 calls its cap logical, since storage keeps up to one pruning period more.

## Round 3

Reviewer: Codex CLI, read-only, on `s4/retention-bounds` at `17b36ef` plus the round-2 findings, in diff mode over `c1fa116..HEAD`. The review, verbatim:

> **Verdict: request changes.**
>
> The phase-in response resolves the spec issue by keeping the monotonicity requirement and tracking boundary discovery and activation in node work. The parent clamp closes Y2’s empty range. For valid M2 stores, G4 still reopens, P4 still returns `expired` for pruned inputs, and handover reuse still checks X, b, and continuity. The clamp delays a prune without increasing F3’s M2 pin bound. Shared compression and the new codec fields work as described. I independently reproduced the genesis ID. Review was static against CW v2026.11.0.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | `state/config.rs:91`, Q1 | The ID still misses persisted compatibility inputs. | Changing fixed `RECEIPT_BYTES` changes frame decoding. Lowering `MAX_ENTRY_BYTES` within the same receipt-count bucket can make G4 reject a previously valid WAL replay under the same ID. `MAX_REPLAY_BLOCKS` also gates reopen. | Encode receipt width and both replay limits. |
> | Low | G4, `store/recover.rs:197` | Restart can accept a store missing the newly required parent. | At non-genesis h, a floor of h and an archive containing only h pass the continuity check. | Reject a floor above `h.saturating_sub(1)`. |
> | Low | R3, RT1, Limits | The M2 file bound is fixed in Limits, but the later physical-height bound still omits section rounding. | CW rounds s down again to a section start. With `L = 345,600`, the first prune can retain 17,920 heights below s. | Add up to one section minus one height to the M3 physical bound. |
> | Low | R3, F3 | The later pin estimate assumes one new pin per epoch. | At `L = 345,600`, CW’s first epoch-boundary prune writes five distinct peaks. | Scope the one-per-period bound to M2 and derive the M3 bound from L. |

### Responses

All four applied, test-first (red commit `9119630`).

- **Medium, replay bounds missing from the ID: fixed.**
  - I listed every constant the storage read paths check (`recover.rs`, `disk.rs`, `archive.rs`, `block.rs`).
  - The ID now also encodes the header's version, the receipt's width (`RECEIPT_BYTES`), the WAL entry's bytes (`MAX_ENTRY_BYTES`) and the WAL blocks G4 reads at restart (`MAX_REPLAY_BLOCKS`, which covers `MAX_PENDING_BLOCKS`).
  - It also encodes the boundary record's layout, which was missing too.
  - `qmdb_config_pinned` mutates each.
- **Low, a floor at h: fixed.**
  - G4 step 3 refuses a floor above h − 1 (above 0 at genesis) as corruption.
  - `restart_halts_on_floor_at_h` checks that a floor at h − 1 reopens and a floor raised to h halts.
- **Low, M3's physical height bound: fixed.** It adds up to 65,535 heights for CW's section rounding.
- **Low, M3's pin estimate: fixed.** The about-one-pin-per-period bound is scoped to M2, where every s is a multiple of 2¹⁸. From M3 it is derived from L once L is fixed (STATUS).

## Round 4

Reviewer: Codex CLI, read-only, on `s4/retention-bounds` at `b77821e`, in diff mode over `17b36ef..HEAD`. The review, verbatim:

> **Verdict — request changes.**
>
> The floor fix is sound against CW v2026.11.0. Pruning records `s ≤ h−1`, CW removes only sections below the rounded boundary, and a crash after the floor write leaves extra entries below `s`. Handover requires `b < h` above genesis. Both genesis paths use floor zero. The new test checks acceptance at `h−1` and rejection at `h`.
>
> The requested replay fields are encoded, and I reproduced the genesis ID. R3’s M3 height formula and deferral of the pin estimate to `L` address the numerical findings. The review was static.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | `state/config.rs:92–110`, Q1 | The ID still misses application storage layout and replay inputs. | The archive descriptor omits the floor key and value schema. Partition suffixes determine where stores open. G4 uses header field offsets, the block digest tag and scheme-1 tag and number. Replay also checks the receipt leaf tag. These can change under the same ID. | Encode these inputs or cover them with an explicit application storage format version. |
> | Low | `state/config.rs:114–147`, Q1 | The new header-version field contradicts the encoding documentation. | The comment specifies u64 big-endian numbers. `header_version` occupies one byte, as confirmed by the vector. | Specify the one-byte version and compression flag and document the exact field order. |
> | Low | R3, RT1 | The revised bounds leave conflicting claims. | R3 still says one pin per prune, though CW inserts each required peak, and R3/RT1 still allow only one extra period despite M3 section rounding. | Describe distinct peak-key growth and qualify the extra retention in both rules. |

### Responses

- **Medium, layout and replay inputs still outside the ID: fixed with the fix the review suggests, an explicit storage format version.**
  - Rounds 1–3 each found more constants to derive, and some inputs are not constants: partition names, record keys and schemas, header field offsets, and the replay's domain tags.
  - The ID now also encodes `format_version` = 1. Q1's ID text says it is bumped for any change to what Kestrel stores or reads back that no other field derives from the code.
  - The derived fields stay, so the constants that change most often cannot drift unnoticed.
  - `qmdb_config_pinned` mutates the version and failed before it was encoded (red commit `13a72b3`).
- **Low, the encoding's documentation: fixed.** `id()` documents each kind: strings as UTF-8, sizes and counts as u64 big-endian, the compression flag and header version as one byte, and the format version as u32 big-endian.
- **Low, conflicting bounds: fixed.**
  - R3 says CW adds an entry for every peak it pins that it had not pinned before.
  - The extra retention from M3 includes up to one archive section, in R3 and RT1.

## Round 5

Reviewer: Codex CLI, read-only, on `s4/retention-bounds` at `1e9d6c0`, in diff mode over `b77821e..HEAD`, asked for defects that matter only. The review, verbatim:

> **Verdict — request changes.**
>
> The format version completes the ID rule for initialized stores, and the encoding documentation matches all 35 fields. I reproduced the genesis ID. The cap and report, tip-parent clamp, 65,536-height sections, and G4 floor check match their tests on static review. I did not run the Rust suite.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | `store/handover.rs:118–125`, Y5 | An interrupted handover can reopen files written under an older format. | The final ID is absent during handover. `begin` opens the archive before checking whether it can reuse it. CW v2026.11.0 rejects old 1,024-height sections whose records map to different sections at 65,536, so the retry fails before reaching cleanup. | Check a durable staging format marker before opening staged stores. Require a fresh directory on mismatch. |
> | Medium | Y4 | The young-chain rule can select a span that handover rejects. | Genesis can still be inside RT1’s time window when `X.height == SPAN_MAX`. Y4 selects `b = 0`, yielding `SPAN_MAX + 1` blocks, while R3 selects `b = 1`. | Make Y4’s no-pins path conditional on the effective R3 boundary being zero. |
> | Low | `docs/STATUS.md:475`, F3 | The M3 pin budget still contradicts the corrected R3 rule. | At `L = 345,600`, the first prune adds five peak keys. The first 365 epoch boundaries yield 2,064 distinct keys. | Remove the M3 estimate and derive it once `L` is fixed. |

### Responses

- **Medium, an interrupted handover under an older format: confirmed. Documented now; the robust fix is an owner question.**
  - Without an ID, `begin` opens the leftover archive to decide whether to reuse it. A leftover written with 1,024-height sections, or under any other format, can fail to open, and the node stops.
  - It stops rather than misreading anything, so no rule is broken. Today the operator wipes the directory, as for an interrupted creation (Q1). Y5 step 2 now says so.
  - No node exists yet (the node runtime is M1), so no directory holds such leftovers.
  - The fix the review suggests is a new mechanism: a staging format marker written before any store, with stores discarded on a mismatch. Per the minimal-mechanisms rule it goes to the owner (STATUS).
- **Medium, Y4 at `X.height = SPAN_MAX`: confirmed, fixed in the spec.**
  - Y4's young chain is now exactly the case where R3's b at X is 0: genesis inside the window and X.height below `SPAN_MAX`.
  - The code already agreed. `retention(0, SPAN_MAX)` is 1, capped, and `retention(0, SPAN_MAX - 1)` is 0 (`retention_capped_at_span_max`). `begin` refuses the span over the cap (`handover_refuses_a_span_over_the_cap`).
- **Low, STATUS F3's M3 estimate: fixed.** It now says the bound is derived from L once L is fixed.

## Round 6

Reviewer: Codex CLI, read-only, on `s4/retention-bounds` at the round-5 responses, in diff mode over `1e9d6c0..HEAD`. The review, verbatim:

> **Verdict — approve with fixes.**
>
> The round-five changes resolve Y4’s cap-boundary bug and remove F3’s incorrect M3 estimate. Given that no node runs yet, a documented pre-upgrade wipe is sufficient for this PR, and the staging marker can remain an owner decision.
>
> The R3 cap and report, tip-parent clamp, 65,536-height sections, and G4 floor check match the implementation and test assertions. I independently reproduced the 35-field configuration ID. I did not run the Rust suite in the read-only sandbox.
>
> | Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | Medium | Y5 step 2, `handover.rs:118` | The wipe is described as recovery after an open failure. An older staged archive can also open and be reused. | There is no staging ID. CW v2026.11.0 checks each record’s section mapping, and heights 0–1,023 map to section 0 under both layouts. | Require a wipe of unfinished staging **before** retrying across a format change. |
> | Low | Y4 | The parenthetical excludes a valid zero-boundary case. | At height 1, R3 keeps genesis as the tip’s parent even if genesis has aged out. | Use effective R3 `b == 0` as the sole condition. |
> | Low | R3, STATUS F3 | The M2 annual pin estimate reads as a bound. | Pruning cadence is measured in heights. Faster blocks can cross more than 480 periods per year. | Qualify the estimate with the 250 ms target. |
> | Low | `crates/execution/README.md:71` | The stated physical retention limit omits pruning slack. | The cap test retains 17 heights with a logical cap of 16. | Apply `SPAN_MAX` to the logical window and sync span, and refer to R3 for physical retention. |

### Responses

All four applied; each is a wording fix.

- **Medium, the wipe described as recovery after a failure:** Y5 step 2 now requires the operator to wipe an unfinished handover *before* a binary with another configuration ID retries it. The leftovers may fail to open, or may open and be reused. STATUS's M2 operator note says the same. The staging marker remains an owner question.
- **Low, Y4's parenthetical:** Y4's young chain is exactly the case where R3's b at X is 0.
- **Low, the pin estimate:** about 480 a year at the 250 ms target, more if blocks come faster, in R3 and F3.
- **Low, the README's limit:** `SPAN_MAX` applies to the retention rule and the sync span; physical retention is R3's, up to one pruning period more.
