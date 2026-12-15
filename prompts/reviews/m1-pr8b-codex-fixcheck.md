You are checking one change in Kestrel (Rust, on Commonware v2026.11.0 in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). Read-only. **Narrow fix check, not a review round** (8b's three rounds are used).

After Codex round 3 (`prompts/reviews/m1-pr8b-codex-r3-output.md`) the owner replaced the progress-based deadline with one total limit per syncing start (decision 0053, D-10). Review only `git show 20d7fe9` and answer:
1. **The deletion:** are the progress signal, its reset rules, and `stalled` fully removed? Does anything still read a progress signal, or read the clock to bound the sync? Do the metrics still count offers, state, blocks and pins, and drive nothing?
2. **The limit:** does `SYNC_LIMIT` (30 minutes, `begin.rs` `join`) bound every path of the syncing start once `join` begins? Check the offer, state sync, backfill, pins and finish. Is it CW's monotonic sleep? Does expiry drop the handover in a state a restart resumes from (Y1.5, Y5)? Can any work survive the drop, such as spawned relay tasks?
3. Does `sync_start_without_answers_stops` prove the limit (it fails with the limit removed)?

Output under about 200 words: verified or not verified, then one line per item with file:line evidence.
