# Codex review: S4 PR 2, #28 and #29 at `7789aec`

Reviewer: Codex, with tests run. Saved verbatim on 2026-12-11. The owner's rulings on it are recorded in `docs/STATUS.md`.

---

**Verdict — reject.** I reviewed PRs #28 and #29 together as `57dd285...7789aec` against Commonware `2a4fd93`. The tests pass at both PR heads. Restart can silently discard evidence of an inconsistent store, and the offline catch-up path stops at block delivery.

| Severity | Location | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | G4 · [recover.rs](/workspace/kestrel/crates/execution/src/store/recover.rs:117) | Restart can accept a history MMR ahead of the boundary. | Pinned `init_at_most(h + 1)` durably discards a complete suffix before the count and root checks. If the retained prefix and QMDB match, `open` succeeds. [Commonware `full.rs`](/tmp/kestrel-commonware/storage/src/merkle/persisted/full.rs:269) | Detect a complete tree ahead of the boundary before truncation. Preserve torn-tail recovery. |
| High | G4 · [recover.rs](/workspace/kestrel/crates/execution/src/store/recover.rs:162) | Replay silently drops a WAL block with a missing parent. | Every `UnknownParent` is treated as a stale fork. A missing parent above the boundary can discard a certified descendant, and intersecting with `known` then drops its supplied finalization. | Check ancestry against the retained WAL before dropping stale forks. Report broken WAL lineage as corruption and surface unresolved finalizations to the caller. |
| High · node integration | G1–G2 · [commit.rs](/workspace/kestrel/crates/execution/src/store/commit.rs:129) | Finalization alone leaves an offline node's execution tip stuck. | `finalize` returns `NotCertified` without retaining the digest. Marshal already fetches the block and its missing ancestors, then delivers them in height order. The simulation acknowledges delivery without calling execution. [Marshal fetch](/workspace/kestrel/vendor/commonware-consensus/src/marshal/core/actor.rs:811) · [Simulation reporter](/workspace/kestrel/sim/src/coded/app.rs:132) | Wire marshal's `Update::Block` handler in `kestrel-node` to execute, certify, and commit each delivered block before acknowledging it. Handle duplicate delivery and use Y1–Y4 when peers have pruned the required blocks. |
| Medium | [disk.rs](/workspace/kestrel/crates/execution/src/store/disk.rs:125) | WAL replay and retention lack an aggregate bound. | A single entry can reach about 529 MiB. Replay collects all retained entries, speculative growth has no cap, and a crash after publication can skip pruning until another commit. | Bound speculative blocks and bytes, replay incrementally, and resume pruning on open after validating the boundary. |
| Medium | G4 · [disk.rs](/workspace/kestrel/crates/execution/src/store/disk.rs:174) | Explicit backend corruption can surface as a generic storage error. | A complete malformed WAL frame produces `Error::Wal`. MMR and QMDB also wrap backend corruption errors. | Map explicit corruption to `Error::Corrupt` and preserve the underlying context. |

For G1, the storage gate checks all three roots before WAL append, waits for sync before success, and writes nothing on a `Reject`. The provisional `Block` supplies changes and receipts, so whole-block transaction execution and full-block durability at vote release are **unverified**. Write checks match `entry_cfg` and the frame fits Commonware's `u32` length. I found no unchecked panic path in the changed Kestrel decoder.

G2–G3 apply each block's own batches in parent order. The boundary sync precedes both stores, and the published tip advances only after both commits. At the pin, QMDB's ordinary open selects the last complete `Commit` and durably trims later operations. Commonware also supports a bounded reopen, so G4's statement that QMDB cannot rewind is inaccurate. M4 passes the supplied anchor size with `ForwardFold` and zero inactive peaks. [Commit order](/workspace/kestrel/crates/execution/src/store/commit.rs:142) · [QMDB reopen](/tmp/kestrel-commonware/storage/src/qmdb/current/mod.rs:455) · [History proof](/workspace/kestrel/crates/execution/src/history/mod.rs:149)

**Missing tests**

- G1 · Check durable contents after rejection and round-trip entries at the codec limits.
- G2–G4 · Cover an offline node through real execution and marshal acknowledgement, including a crash before acknowledgement and duplicate delivery.
- G4 · Inject torn writes within sync operations and test a genuinely ahead MMR, a missing live WAL parent, and restart before pruning.
- M2–M4 · Inject a wrong applied MMR root and test proof serving against the published anchor during a commit.

**Anything to simplify**

- Keep the segmented WAL, move the entry into append to avoid a full clone, and derive the byte cap from the protocol and execution limits.
- Keep the provisional HeaderV1 prefix reader and crash hooks internal. Use marshal's durable delivery to supply catch-up and restart finality.

**Test results.** `4392ebd` passed `cargo test -p kestrel-execution --locked` with 23 passed and 3 ignored. `7789aec` passed that command and `cargo nextest run -p kestrel-execution` with 38 passed and 3 ignored or skipped each. The dedicated crash filter passed all four tests, including the seven-stop scenario. I reran the tip after clearing temporary artifacts shared between the two builds. The historical red commits and mutation runs are **unverified** because the public PR history exposes only the implementation commits. The checkout is clean.

---

## Round 2: re-check of #28 and #29 after the fixes

Reviewer: Claude (advisor), standing in because Codex's safety filter kept blocking the re-check. Ran the `kestrel-execution` tests; the simulation was covered by CI. Recorded on 2026-12-11 from the owner's summary. Both pull requests were then merged.

- **Red-first commit:** `2f6727c` fails exactly the 14 named tests. The head passes 54.
- **Replay bound:** the 99-block bound at restart is sound. The speculative cap counts WAL contents, so restart reads at most three windows of 32 + 1 blocks.
- **Corruption mapping:** `Error::Corrupt` is mapped correctly on the current paths.

Carried into later pull requests:

- **PR 3 (proof serving):** a request for pruned or out-of-range data (CW `ElementPruned`, `RangeOutOfBounds`) gets a "not available" reply and never stops the node. The requested range is checked against the retained window before any proof is built.
- **PR 4 (sync):** an error caused by peer-supplied data (for example `MissingNode` from missing or invalid pins in `init_sync`) means "reject the peer and try another", never `Error::Corrupt`. Sync errors are classified separately from local-store corruption, with tests.
- **Small tests for PR 3:** unit tests for the corruption classifier (each variant gives the expected class); a boundary record with both `Metadata` copies damaged halts; a restart with exactly 99 retained WAL blocks succeeds.
