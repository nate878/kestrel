You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; the storage and runtime crates are in `~/.cargo/registry/src/*/commonware-{storage,runtime}-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 of 3, the last. This is safety code: key retirement and the signer record.

**Earlier rounds:** `prompts/reviews/m1-pr5a-codex-findings.md`, with outputs `m1-pr5a-codex-r1-output.md` and `m1-pr5a-codex-r2-output.md`. The owner decided both Highs; decision 0040 records them, and they are settled:
- **D-4:** every record write syncs twice. The residual joins F1.
- **D-5:** voting is decided by configuration, and a non-voting node never has a signer record. K1 step 1, the empty-record state and `Startup::Observe` are deleted (`Observe` lives in 5b). A voter whose record is missing, lacks one of the two `Metadata` copies, or holds neither KEY nor BINDING stops with `Missing`. Round 1's zero-length check is dropped. Open never creates a copy, and a stray blob is corruption.

Also since round 2:
- the K5 wording: crashes before and after the first sync, and when the removed value is zeroized;
- the failure table, which now splits a lost record (stops) from a lost journal (retires);
- the K1 renumbering (steps 1–6) and the references to it;
- the damage test's stated expectations;
- the raw-copy check before a reopen;
- `Error::Rng(cause)` and `Error::Generate`;
- the u64::MAX version panic, added to the upstream issue draft.

**Review** `git diff origin/main...HEAD`, focusing on `git diff 8c96afc..HEAD`.

## Check

1. **D-5 in code.**
   - Can a voter's lost, partial or damaged record open as anything but `Missing`, `Corrupt` or its true contents? Consider no partition, one copy absent, both copies empty, one damaged copy beside an empty one, both damaged, and stray blobs.
   - Can `open` create or modify any blob before it fails?
   - Does `create` followed by `new_key` (provisioning) still work, and does a `create` without `new_key` open as `Missing`?
2. **Spec and docs.** Do the record's states, Open, K1 (renumbered), K2, K5, the failure table, T5's row, decision 0040 D-5, the README and STATUS match the code exactly? Is every reference to K1's old numbering updated?
3. **Round 2's fixes.** Are they correct, and could each new or changed test fail?
4. **Anything new:** panics reachable from disk input, unzeroized copies Kestrel holds, and errors without context.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (D-1 to D-5) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
