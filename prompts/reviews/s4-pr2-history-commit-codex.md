# Codex review: S4 PR 2, history, receipts and the commit pipeline

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** build the history MMR and the receipt BMT behind two of the header's roots, and the path by which a block becomes durable and visible: the certification gate, finalized application in parent order behind one boundary record, publication after commit, and restart recovery (storage spec M1–M4, R1–R2, G1–G4, Q4).

The stack is two pull requests, reviewed as one:

| PR | Branch | Concern |
| --- | --- | --- |
| 2a | `s4/history` | `history` (persisted CW `merkle::full` MMR, M1–M4) and `receipts` (CW `bmt`, R1–R2), with vectors |
| 2b | `s4/commit` | `store`: certification (G1), commit and publication (G2–G3), restart (G4), Q4, M2; the provisional WAL entry; spec and README updates |

**Attached:**
- `CLAUDE.md`, `crates/execution/README.md`
- `docs/spec/storage.md` (Q1, Q4, G1–G4, M1–M4, R1–R2, Limits, Failure handling, Open questions O-S4)
- `docs/spec/wallet-trust.md` (Definitions; HeaderV1; Receipt; H1)
- the diff: `git diff main...s4/commit`

## Owner decisions (do not reopen)

1. The storage configuration ID is chain-independent, written only after genesis commits, and creation refuses a non-fresh directory (Q1, PR #27).
2. Variable-size QMDB with the pinned codecs (decision 0024).

## Check

1. **G1.** Can `Store::certify` answer success before execution, any of the three root checks, or the WAL sync has completed? Can a refused block leave anything in the WAL, the MMR or QMDB?
2. **G2 and G3.** Is each block's own state and history batch applied, never a descendant's, strictly in parent order? Is the boundary record durable before either store moves? Can the published tip move before both stores commit, or ever move backward?
3. **G4.** For a crash at every point (before and after the WAL write, the boundary write, the MMR sync, the QMDB commit and publication), does `Store::open` end with both stores at the record's height, with no finalized block lost? Is every other store state reported as `Error::Corrupt` rather than repaired or ignored? Check `init_at_most` and QMDB's rewind against the pinned source.
4. **Bounds and decoding.** Every WAL entry written must decode under the read bounds (`store::block::entry_cfg`): is any combination of header, changes and receipts accepted by `certify` that the codec would refuse on replay? Are there `unwrap`, `expect`, `panic!` or unchecked arithmetic on disk input?
5. **M4.** Is every history proof built at the anchor's size with `inactive_peaks = 0` and `ForwardFold`?
6. **New mechanisms; say if any is larger than needed:**
   - the provisional WAL: CW `journal::segmented::variable`, one section per height, pruned below h − 1 after each commit;
   - its entry `(header bytes, changes, receipts)` and the bounds `MAX_CHANGES`/`MAX_RECEIPTS` (O-S4);
   - a HeaderV1-prefix reader in `kestrel-execution` (the protocol crate has no spec yet);
   - `Store::open(finalized)`: consensus supplies the finalized digests above the boundary;
   - test-only stop points and a wrong-root fault (`#[cfg(test)]`).
7. **Tests.** Each safety guard was removed once to confirm a test fails (results in the pull request). Is any G or M rule untested?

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
