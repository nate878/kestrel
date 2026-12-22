You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: V2's validity lookup and G4's restart.

**What this change is meant to do** (M1 PR 3a; plan `docs/superpowers/plans/2026-12-13-m1-pr3-recent-index-and-building.md`, PR 3a; decision 0038; execution spec V2):
- V2's walk no longer reads the retained-block archive. The store keeps an in-memory `recent::Index` of committed headers (digest, parent, `timestamp_ms`) for at most `RECENT_HEIGHTS` (12,000) heights up to the committed one.
  - `commit` extends it at G2 step 4.
  - `open` (G4) rebuilds it from the archive from `max(floor, h + 1 − 12,000)` to `h`, after the archive's checks. A handover's `finish` ends in `open`.
  - A header that does not extend the previous one is corruption. So is a committed height the walk needs that the index lacks or holds for another block.
- The walk reads unfinalized ancestors from the blocks this call executed and from G1's cache, as before, now as `Link`s, without decoding or hashing headers.
- `kestrel_protocol::header::Header` gains `timestamp_ms`, which is read from the prefix it already parsed.
- Decision 0038 also records owner decisions for the later PRs 3b and 3c; review only its 3a parts.
- Owner decision, not to be reopened: no G4 check of the archive floor against V2's window (#69, round 2).

**Review** `git diff origin/main...HEAD`. Its base also carries the merged plan PR #72, which is docs only.

## Check

1. **Equivalence.** For every block the store can certify, does the walk find exactly the ancestors D-5's archive walk found (the diff's removed code), and refuse exactly what it refused?
   - Is the index's span enough for the lowest certifiable block (the committed height + 1)?
   - Can the index ever hold a height above the committed one, or a header that is not on the committed chain?
2. **The index's lifecycle.**
   - Is it correct after `create` (genesis), each commit, a crash at each G2 point followed by `open`, a prune, and a handover's `finish`?
   - Can a crash between the archive's `put` and the push leave a running store inconsistent? (A crash ends the process.)
3. **Corruption.** Is every failure an `Error::Corrupt` with context? Is there any `unwrap`, `panic` or overflow reachable from disk?
4. **Cost.** Memory is bounded at 12,000 links. `open` reads at most 12,000 archive entries whole, receipts included. Is anything unbounded?
5. **Tests and docs.** Do `index_rebuild_refuses_broken_links`, `recent_index_rebuilt_at_open` and `index_covers_the_archive_after_handover` prove the rule? Do the spec's V2 text, the execution and protocol READMEs and STATUS match the code?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
