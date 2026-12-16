You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`; consensus vendored in `vendor/commonware-consensus`). The project rules are in `CLAUDE.md`. You have read-only access to the repository.

**Mode:** diff, round 3 of 3, the last (safety code: the wallet's trust and storage). M1 PR 9c-1, plan `docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md` Task 10; decision 0054. Spec `docs/spec/wallet-trust.md`: E1, E2, E4, W1–W3, X1, X1a–X1e, B1, B2, P1.

**Review** `git diff origin/m1/pr9b2-devnet...HEAD -- crates docs/spec/wallet-trust.md`. The base branch is reviewed separately; ignore its changes.

Round 2 rejected with a High in round 1's spot (object-directory durability), a process-rule-3 stop. The owner approved a simpler design: objects in a CW contiguous variable journal (`wallet-objects`) beside the Metadata, opened with `init_at_most(count)`; and the five Mediums as proposed. Rulings and the CW crash-behaviour citations: `prompts/reviews/m1-pr9c1-codex-findings.md` (Code round 2) and decision 0054 ("Owner ruling after 9c-1's process-rule-3 stop in code round 2"). Fixes: `git show 8953c90`.

## Check
1. **The journal store (`store.rs`).** Against pinned CW's `journal/contiguous/variable.rs` and the tokio storage:
   - Can a power cut at any point of `commit` (between appends, after the journal sync, inside or after the Metadata sync) leave state that opens as something never committed, or lose something committed without `Error::Corrupt`?
   - Is `init_at_most(index.len())` after the Metadata exactly W3's discard, including when the cap is below the journal's synced size and watermark? Is the `size() != count` check complete?
   - X1d: the reset commits the empty index before the journal is opened at most 0. Can the old chain's objects ever be read or counted for the new chain?
   - Does `commit(self)` leave nothing readable after a failure or cancellation?
   - Are the decoders exact (keys 2 and 3 only, the chain state, the index with each digest once), and is any disk-reachable path able to panic in Kestrel's code?
2. **`load_anchor`.** The bundle is the fixed `HEADER_M1` bytes then the finalization, accepted again by `Anchor::accept` from the genesis anchor. Sound?
3. **The other Mediums:** `verify_finalization`'s committee-size bound before decoding (B1); `Pins`'s empty history root.
4. **Tests.** Do `uncommitted_object_discarded`, `damaged_object_is_corrupt`, `reset_discards_old_objects`, `unexpected_key_is_corrupt`, `stored_anchor_rechecked`, `verify_finalization_bounds_by_committee` and the history-root case prove their rules?
5. **Spec.** Do W1–W3 and X1d now match the code exactly?

## Rules
- Verify against the code, the spec and pinned Commonware. Mark anything you cannot verify as "unverified".
- Do not reopen decision 0054's approved choices. The CLI parts of X1a–X1e (selector, marker, lock, labels, creating the storage directory before the runtime) are 9c-3's.

## Output
Keep it under about 500 words.
- A verdict: approve, approve with fixes, or reject.
- A findings table: severity | file:line | issue | evidence | smallest fix.
