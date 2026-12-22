You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: the node's start, which opens the stores, applies the signer's K1 and runs K3's BINDING writes.

**What this change is meant to do** (M1 PR 6c; plan `docs/superpowers/plans/2026-12-14-m1-pr6-node.md`, Task 5; network D2; storage G4, Q1, R3; signer K1, K3, K5; execution AP6; decisions 0041 (D-1, D-4), 0043 and 0045):
- **`node::limits::raise_nofile`** (D2; decision 0041 D-4): raises the soft `RLIMIT_NOFILE` to the hard limit, capped at `OPEN_MAX` on macOS, and refuses a hard limit below 4,096.
- **`node::own_votes`** (K3; decision 0043, which corrects 0041 D-1): `OwnVotes` wraps the vote channel's sender as a `LimitedSender` whose `check` always succeeds; its checked sender raises an `EpochCell` from the vote's epoch, then forwards the same bytes and priority to the inner checked sender, or answers rejected when the inner check refused every peer. `OwnReported` raises the cell for this member's replayed votes.
- **`node::start::start`**, in order:
  1. G4's `Store::open`;
  2. D2: the chain ID in the committed tip's header (read from the archive) must be the genesis body's hash;
  3. for a voter, `Record::open` and K1 for epoch 0; a retired key stops with K5's message;
  4. AP6's input: the synced entry's finalization is decoded (corrupt if not), and `start::floor` picks the newer of it and marshal's newest. The engine (6d) reads marshal's newest from the archive it opens; that wiring is not in this PR;
  5. the record's task: `record_vote` for each epoch the cell rises to;
  6. the retention task: every 60 s, `prune(tip − 72,000)` (RT0's hour at BV1's 50 ms spacing), with an error log and the `retention_capped` counter on `Retention::capped`.
- **Execution, Q1's ID check:** `check_id` now lists the configuration partition first and refuses a missing one before CW's `Metadata::init`, which would create it. So a refused start creates nothing (D2).
- **Docs:** decisions 0043 and 0045, the node README, STATUS.

**Review** `git diff origin/main...HEAD` (6a #85 and 6b #86 are merged and reviewed).

## Check

1. **D2's "never creates or removes anything."** Can any refused start (no stores, a partial store, a voter with no record, a record with no stores, another chain) create or change a partition? Look at `Store::open`'s order (`crates/execution/src/store/recover.rs`), Q1's check, and `Record::open`'s copy check.
2. **K1 and K5.** Is K1 applied before anything that could vote? Is a retirement durable before `start` returns? Does a non-voting node ever open or touch the record?
3. **K3's record task.**
   - Can a raise be lost? Can it write an epoch the node never voted in, or move BINDING back?
   - Does a failed write stop the node? Does `Running::stopped` resolve on every failure (store or record)?
   - Can `record_vote` ever block voting?
4. **`OwnVotes`' transparency** (decision 0043): through `Sender::send`, does the result equal the bare sender's in every case (recipients, bytes, priority, rejection)? Is any vote missed: one that does not decode as `Vote<Scheme, D>`, or a `Constructed` vote dropped by the batcher (`simplex/actors/batcher/ingress.rs:133-150`)?
5. **D2's chain-ID check.** Is reading the tip's header from the archive sound after a state-sync handover (storage Y5) and after pruning (R3)? Could a wrong genesis pass?
6. **AP6.** Is "newer by round" the right comparison between marshal's newest finalization and the synced entry's? Is decoding with `MAX_ADMITTED` and `FINALIZATION_MAX` right?
7. **R3's retention.** Is b = tip − 72,000 at least RT0's hour, and non-decreasing as the tip grows? Is pruning through the store writer every 60 s safe against delivery and certification (`node::store`)? Does a store error end the task cleanly?
8. **`raise_nofile`:** the `unsafe` blocks, the macOS cap, and the `rlim_cur` > target case.
9. **Tests.** Could each fail? What is missing?
10. **Docs:** do the README, decision 0045 and STATUS match the code?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040, 0041, 0043) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
