You are checking fixes in one change to Kestrel, a small post-quantum proof-of-stake payments chain in Rust on Commonware (pinned v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). Rules: `CLAUDE.md`. Read-only.

**Mode: narrow fix check, not a review round.** M1 PR 8a's Codex round 3 (`prompts/reviews/m1-pr8a-codex-r3-output.md`) found 1 High and 2 Medium. The owner asks only whether the fixes in commit `7dbc351` close them. Do not review anything else, and raise no new findings unless a fix itself introduces a defect.

Review `git show 7dbc351` against the three round-3 findings:
1. **High:** losing the oldest state-sizes blob looked like ordinary pruning. Fix: the sizes record's origin is a second key of the archive's floor metadata (0 at creation, X at a handover, written before the record starts); G4 step 3 (`archive.check_sizes`) requires the record to start at or below max(origin, floor) and end at h. Test `restart_halts_on_sizes_record_missing_its_oldest_blob`.
2. **Medium:** backfill served below the durable floor after an interrupted prune. Fix: `backfill_block` checks the floor first. Test `backfill_stops_at_the_durable_floor`.
3. **Medium:** aborting `Sync.handle` left the resolver running. Fix: the handle's task owns the resolver (`Owned`, whose drop aborts it and closes the routes). Test `sync_handle_owns_the_resolver`.

For each: closed, partly closed, or not closed, with file:line evidence; and whether its test would fail without the fix. Also: can a crash between writing the origin and starting the record (handover `start_sizes`, creation `set_floor(0)`/`set_origin(0)`) leave a store that G4 wrongly refuses or wrongly accepts?

Output under about 300 words: a verdict (fixes verified / not verified), then one line per finding.
