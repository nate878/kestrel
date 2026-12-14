You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; the storage and runtime crates are in `~/.cargo/registry/src/*/commonware-{storage,runtime}-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: the signer's startup decision and vote recording.

**What this change is meant to do** (M1 PR 5b; plan `docs/superpowers/plans/2026-12-13-m1-pr5-signer.md`, PR 5b; signer spec K0, K1, K3; decision 0040, D-1 to D-4):
- **`Record::start(chain_id, epoch)`:** K1, steps 1–7 in order.
  - It returns `Observe`, `Vote(key)` or `Retired(reason)`.
  - A retirement runs K5 (a two-sync write) before it returns.
  - `Reason`'s `Display` is the signer spec's M2 exit message.
  - Step 6 uses CW `Storage::scan`: `PartitionMissing` or an empty list means the journal holds no blob.
- **`Record::record_vote(epoch)`:** K3, forward only, using the Writes rule's two syncs. Only a voting key records votes.
- **`journal_partition`:** the voter's partition name.
- K0 needs no code in M1 (D-1).
- **PR 6's plan:** carries requirements 9–12.

5a (#82: the record, K5, K6 steps 1–3) is the base, under separate review. Its settled decisions are D-1 to D-4 in decision 0040.

**Review** `git diff m1/pr5a-record...HEAD`.

## Check

1. **K1.**
   - Is each step exactly the spec's, in its order? That covers steps 4–6 when several apply, and `voted = 0` with any epoch.
   - Is any retirement durable before `Retired` returns?
   - Can a healthy key be falsely retired? Consider a crash at K3's write, a journal partition that exists, and a new epoch.
   - Can a key that should be retired vote?
2. **The journal check.**
   - Does `holds_blob` on `journal_partition` match what Simplex's voter writes? Check CW consensus `simplex/actors/voter` and its segmented journal (`storage/src/journal/segmented`): when is the first blob created, and does pruning ever leave a voted epoch's partition empty?
   - Is the name's format exactly the spec's?
3. **K3.**
   - Is it forward-only and written by the Writes rule?
   - Is a stop at each of its syncs safe?
   - Is the refusal without a voting key right?
4. **Errors and panics:** any reachable from disk input? Does `Debug` leak the key?
5. **Tests and docs.**
   - Do the tests prove each K1 step and K3, and could each fail?
   - Do the spec's test lists, the README, STATUS and PR 6's requirements 9–12 match the code?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
