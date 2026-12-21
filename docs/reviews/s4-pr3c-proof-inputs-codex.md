# Codex review: S4 PR 3c, store-side proof inputs

This is a code review of my own project, Kestrel: a small proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`. Please treat its hard rules as fixed.

**Mode:** spec and diff, round 1.

**What this change does:** the third part of S4 PR 3 (proof serving). The store hands a proof job everything it needs, read in one step at the published tip:
- `Store::state_inputs(account)` returns:
  - the tip's header bytes;
  - the canonical QMDB root;
  - Commonware's present-value proof or absence proof (P1, wallet-trust S1).
- `Store::receipt_inputs(height)` returns:
  - the tip's header bytes as the anchor;
  - the block's header bytes and receipts from the retained-block archive;
  - below the tip only, the block's history MMR proof at the tip's size (P4, M4, H1 kinds 0 and 1).
- **Expired:** a height above the tip, below the archive's floor and no longer held, or whose MMR leaf is pruned, is `Expired`, never corruption. A block between the archive's floor and the tip that the archive does not hold is treated as corruption.
- **Pruning:** `prune_retained(b)` now also prunes the history MMR below the same m = min(b, tip).

**Design point to check:** the spec's P4 used to say that pruning skips data a running job holds. The store is single-owner (reads borrow it, and a commit owns it), so this PR instead has each job copy its inputs out of the store when it starts. The job owns those copies, so later commits and pruning cannot affect them, and nothing is pinned inside the store. P4 is reworded to say so.

The node's request handling (P2, P3, P5, P6) is the next PR.

**Commits** on `s4/proof-inputs` (diff: `git diff main...s4/proof-inputs`):
- the spec change (P1, P4, M3, R3);
- `45a55bc` (**tests first**): the two methods stubbed. Three tests fail here: `receipt_inputs_at_published_tip`, `inputs_at_published_tip_across_commit` and `prune_during_proof_job`;
- the implementation, the README and STATUS.

**Attached:**
- `CLAUDE.md`, `crates/execution/README.md`
- `docs/spec/storage.md` (Q6, G2, G3, M3, M4, R2, R3, P1–P6, Changelog)
- `docs/spec/wallet-trust.md` (State proof, Receipt proof, S1, S2, H1, RT0–RT5)
- the diff

## Decisions already made (please don't reopen)

1. The retained-block archive and its floor (PR 3b, merged).
2. Tip-only state proofs (Q6).
3. A request for pruned or out-of-range data gets an `expired` reply and never stops the node.

## Questions for the review

1. **One step at the tip.** Do both methods read the anchor header, the state or archive data and the MMR proof at the same published tip? Could any input come from a different height than the anchor?
2. **Kinds.** Is the tip itself served as kind 0 (no history proof) and every lower block as kind 1, with `historical_proof(leaves = tip, loc = height)`? Does that match wallet-trust H1 and M4?
3. **Expired versus corruption.** Is each `Expired` case really "not available", and is the one corruption case (a block between the floor and the tip missing from the archive) really impossible in a healthy store?
4. **Pruning the MMR with the archive.** Is pruning the history MMR below m safe across a restart (G4's leaf-count and root checks), and in either order relative to the archive prune if the node stops in between?
5. **Owned inputs instead of pins.** Is the reworded P4 sound? Are the copied inputs bounded (one block's receipts, one header pair, at most 122 MMR digests per job), given the job limits the next PR adds?
6. **Tests.** Do the tests verify the inputs the way the wallet will (receipt branch against `receipts_root`, block against the anchor, state proof against scheme 1 of the root)? Is anything important unchecked?
7. **Simplicity.** Is any part larger than it needs to be?

## Guidelines

- Check claims against the attached files and the pinned Commonware source.
- Mark anything you could not check as "unverified".
- Please don't suggest protocols that need n ≥ 5f+1.
- Please don't reopen settled decisions unless one conflicts with a hard rule.

## Output

About 800 words at most.

1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Possible simplifications: one line each.
