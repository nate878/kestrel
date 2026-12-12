# Codex review: S4 PR 4d, T13 and serving a sync (diff mode)

**Mode:** diff. Review `git diff s4/staging-marker...HEAD`: this PR is stacked on PR 4c3 (`s4/staging-marker`, under review separately).

**Spec:** `docs/spec/storage.md` Y6 (new) and T13 (restated); Y1–Y5 for context. CW at `2a4fd93`: `qmdb/sync/source.rs` (`Source`, the `Arc`, `Option` and `AsyncRwLock` impls), `qmdb/any` `serve`.

**What changed:**
- `State::offer`, `Store::sync_offer`, and `Source` for `State` and `Store` (`crates/execution/src/state/sync.rs`, `store/serve.rs`), with the test `served_offer_syncs_while_the_member_commits`.
- `sim/`: members share their stores in a lock slot as the node does (`coded/exec.rs`); the T13 scenario `scenarios/s4_sync_from_empty.rs`; the sim's receipts gain the wallet's version byte; `sim` depends on `kestrel-node` and `kestrel-wallet`.

**Please check:**
1. **Y6 serving.** Is an offer read with the tip header always consistent (same commit)? Does serving at an earlier `size` after later commits rely on anything CW does not guarantee (pruning, the bitmap, the grafted tree)? Can a serving read hold the store's lock in a way that stalls commits without bound?
2. **T13's claims.** Does each step of the spec's T13 hold in the scenario as written: both kills mid-step, the held-run reuse, each faulty peer refused for the stated reason, short batches only slowing the sync, the pass bar (roots and blocks b … X equal X's and the members')? Is anything asserted that a broken implementation would still pass?
3. **Determinism and bounds.** Is the scenario reproducible from its seed, and are its waits bounded?
4. **Spec.** Do Y6 and T13 state exactly what the code and the scenario do, each rule with its test?

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
