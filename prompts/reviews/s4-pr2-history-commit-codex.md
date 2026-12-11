# Codex review: S4 PR 2, history, receipts and the commit pipeline

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff, round 2: one re-check of your round-1 reject (`prompts/reviews/s4-pr2-history-commit-codex-findings.md`, attached).

**What this change is meant to do:** build the history MMR and the receipt BMT behind two of the header's roots, and the path by which a block becomes durable and visible: the certification gate, finalized application in parent order behind one boundary record, publication after commit, restart recovery and catch-up by delivered finalized blocks (storage spec M1–M4, R1–R2, G1–G5, Q3, Q4).

The stack is two pull requests, reviewed as one:

| PR | Branch | Concern |
| --- | --- | --- |
| #28 (2a) | `s4/history` | `history` (persisted CW `merkle::full` MMR, M1–M4) and `receipts` (CW `bmt`, R1–R2), with vectors |
| #29 (2b) | `s4/commit` | `store`: certification (G1), commit and publication (G2–G3), restart (G4), catch-up (G5), Q4, M2; the provisional WAL entry; the sim's execution of delivered blocks; spec and README updates |

**Since round 1** (`7789aec`), in order on `s4/commit`:
- `3cf3413`: your review, saved verbatim;
- `2f6727c` (**red**): the new tests and the sim scenario against stubbed APIs. At this commit 14 store tests and `s4_offline_member_catches_up` fail; `rejected_blocks_leave_nothing_durable` and `wal_entries_round_trip_at_codec_limits` pass (regression tests for behaviour that was already right). Check out this commit to verify;
- `3483fcc`: the fixes;
- `b264ea5` on `s4/history`: `History::init` loses `init_at_most`; merged into `s4/commit` as `43603d9`, with call sites in `a14bb58`.

**Attached:**
- `CLAUDE.md`, `crates/execution/README.md`
- `prompts/reviews/s4-pr2-history-commit-codex-findings.md` (your round 1)
- `docs/spec/storage.md` (Q1, Q3, Q4, G1–G5, M1–M4, R1–R2, Limits, Failure handling, Open questions O-S4, Changelog)
- `docs/spec/wallet-trust.md` (Definitions; HeaderV1; Receipt; H1)
- the diffs: `git diff 7789aec...s4/commit` (round 2) and `git diff main...s4/commit` (whole stack)

## Owner decisions (do not reopen)

1. The storage configuration ID is chain-independent, written only after genesis commits, and creation refuses a non-fresh directory (Q1, PR #27).
2. Variable-size QMDB with the pinned codecs (decision 0024).
3. Rulings on your round 1 (2026-12-11): the provisional WAL format and limits stand as O-S4; the HeaderV1-prefix reader stays in `kestrel-execution` (a STATUS item moves it to `kestrel-protocol` later); catch-up is G5, with `kestrel-node`'s marshal wiring an M1 STATUS item (Y1–Y4 when peers have pruned); WAL pruning below h − 1 is G2 step 4; test-only hooks are fine.
4. Proof serving against the published anchor during a commit is tested in PR 3, with proof serving.

## Check

1. **Each round-1 finding.** Is it fixed, and does its test fail without the fix? Say "fixed", "partly fixed" or "not fixed", with evidence:
   - G4, MMR ahead: `Store::open` opens the MMR with CW `init` and halts on any count but h or h + 1. Does CW `init` keep every complete leaf and recover only a torn tail?
   - G4, replay lineage: a WAL block above h with a parent in neither the committed chain, the replayed blocks nor a stale fork halts; finalizations at h or h − 1 that conflict, or that name a stale block, halt; unheld ones are returned.
   - Catch-up: `Store::deliver` (G5) and the sim's executor (`sim/src/coded/exec.rs`): idempotent under duplicate delivery and a crash before acknowledgement? Does the sim acknowledge only after `deliver` returns?
   - Aggregate bounds: the speculative cap counts the WAL above the committed height (blocks and entry bytes); delivered finalized blocks bypass it; replay holds one block at a time and refuses more than `3 × (MAX_PENDING_BLOCKS + 1)` from h − 1 up. Is that bound sound, and can the cap stall progress?
   - Corruption mapping (`store/corrupt.rs`): are the variants chosen right against the pinned source, and is any explicit-corruption variant missed?
   - G4 wording on QMDB's bounded reopen.
2. **Regressions.** Did round 2 break G1–G3, or add a path where a refusal writes anything, or where `deliver` commits a block that is not the next in parent order?
3. **Hard rules.** Any `unwrap`, `expect`, `panic!` or unchecked arithmetic on disk or network input; any unbounded allocation from the WAL or a delivered block; any task not spawned through Commonware's runtime (the sim's executor)?
4. **New mechanisms; say if any is larger than needed:** `Store::deliver`, `Store::propose`, the WAL's per-section size accounting, the replay list of (section, offset), the corruption classifier, the sim's reference executor (`Oracle`).

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
