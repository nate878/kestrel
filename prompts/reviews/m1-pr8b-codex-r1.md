You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of at most 3 (safety code: state sync from network input, storage handover). M1 PR 8b, the syncing node: plan `docs/superpowers/plans/2026-12-15-m1-pr8-state-sync.md` Tasks 4–5; decision `docs/decisions/0053-m1-pr8-state-sync.md` (D-1 to D-7 approved by the owner). 8a (serving, reviewed separately) is the base.

**What it does:**
- `crates/execution/src/state/{sync,window}.rs` (D-1): `State::sync` and `Handover::sync_state` run from one offer and its source; `PEERS_MAX`, `RETRIES_PER_PEER`, the window's timeout and retries are deleted (the node's resolver retries and chooses peers). `SyncError::Refused(Reject)` replaces `Failed(Vec<Reject>)`. The window passes the source's CW `Feedback` through, and rejects a malformed response, or a last-commit response that does not prove it, through that feedback to take the next answer; without feedback the attempt ends. `read_response` decodes a reply in the state's codec.
- `crates/node/src/sync/source.rs`: `StateSource`, the CW qmdb `Source` over the resolver (`Key::State`). An undecodable reply is refused at once; the first that decodes goes to CW's sync engine with feedback; a spawned relay task maps each verdict to the resolver (`accept` / `refuse`, which blocks the peer) and feeds the next peer's reply as the next candidate. `Progress`: D-1's metrics, on accepted replies only.
- `crates/node/src/sync/begin.rs` (D-5): `Begin::Genesis | Sync(Fetch)` in `start::Config`. `join` opens stores that already open; else takes X from the first offer reply whose finalization verifies under the genesis committee and names its header (`checked_tip`), holds that reply unjudged through the state sync, backfills to b, finishes with a peer's pins.
- Tests moved to `crates/node/src/engine_sync_tests.rs`; sim callers pass `Begin::Genesis` (8c adds the syncing scenarios).
- Specs: storage Y1.4, Y1.5, Y5 (the syncing start), Limits, failure table.

**Review** `git diff origin/m1/pr8a-sync-serving...HEAD`, with `docs/spec/storage.md` (Y1–Y5, Limits) and decision 0053.

## Check

1. **Feedback contract** (`qmdb/sync/source.rs` `Feedback`, `qmdb/sync/engine.rs`): does the window's reject-and-take-next loop, and the relay task, follow CW's contract (one verdict per candidate; dropped feedback cancels)? Can a refusal of an honest peer happen (a local fault judged as the peer's), or a bad reply be accepted? Is a verdict ever lost so the resolver's request waits forever?
2. **Bounds** (hard rule: network input never causes unbounded queues, retries or allocations): relay tasks per request, the window's caps (`BUFFERED_*`) now that rejected responses are replaced, the offer reply held through the whole state sync (does CW's resolver time anything out while a verdict is pending?), retries with no per-sync limit against a network of only faulty peers.
3. **The syncing start:** is X authentic (finalization verified under the right committee, naming a header whose digest is recomputed)? Is a stale or lagging offer safe (the serving peer's sizes record, Y6.2)? Is b right (Y2, `Handover::begin`)? Can a crash at any point leave stores that `join`'s first `Store::open` mis-classifies (e.g. a corrupt complete store treated as "not synced")?
4. **Deleted rules (D-1):** does removing the per-peer retries and the peer limit lose a property Y1 relied on (bounded work per sync, reporting a failed sync)?
5. Do the tests prove their spec lines (`faulty_sources_end_the_attempt`, `rejected_response_takes_the_next_candidate`, `state_source_over_the_resolver`, `refused_reply_blocks_the_peer`, `offer_finalization_must_verify`)?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0052, and 0053's D-1 to D-7) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
