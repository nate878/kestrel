# Codex findings: storage spec (spec mode), round 1

Reviewer: Codex. Pull request #25 at `fb20a13`. Verbatim review as received; the owner's instructions on it follow at the end.

---

**Verdict — reject.** PR #25 at `fb20a13` needs changes before S4 implementation. Y1 supplies the wrong root to Commonware’s sync engine, Y2 omits the retained history leaves, and Q3–Q4 need an explicit durability and publication boundary.

I checked the vendored consensus source and the checksum-matched `commonware-storage` 2026.11.0 crate at `2a4fd93`. Both decision 0024 corrections check out: QMDB fixes `BackwardFold`, and the widened receipt is 132 bytes. The pinned BMT and historical MMR proof APIs support the proposed proof formats.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [Y1](/workspace/kestrel/docs/spec/storage.md:121) | Sync targets the canonical Current root. | `Database::target()` uses `ops_root()` and an operation range. The engine verifies operations against that root. [CW Current sync](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/qmdb/current/sync/mod.rs#L7-L24) | Authenticate the ops root with `OpsRootWitness` against the certified canonical root. Validate the operation range and safe start before replay. Recheck the rebuilt canonical root before installing it. |
| High | [Y2](/workspace/kestrel/docs/spec/storage.md:124) | Pins alone cannot restore proof-serving history. | On fresh storage, `init_sync` starts at the range’s lower boundary. The upstream test then appends the suffix. [CW `full.rs`](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/merkle/persisted/full.rs#L2813-L2860) | Fetch ordered pins at the retention boundary and append retained block digests through `X.height − 1`. Verify against X before activation. Specify receipt and header backfill and bootstrap from genesis. |
| High | [Q3–Q4, M2](/workspace/kestrel/docs/spec/storage.md:73) | The certification and publication gates are underspecified. | Applying a descendant batch can apply its pending ancestors. Commonware applies and syncs separately. [CW QMDB lifecycle](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/qmdb/mod.rs#L16-L24) | Require complete execution, validation and durable block storage before certification succeeds. Apply finalized blocks in parent order after the certified WAL write. Publish the tip only after the storage commit succeeds. |
| Medium | [Q4, M1–M4](/workspace/kestrel/docs/spec/storage.md:76) | The post-append check depends on a successor header that may never arrive. | Header h commits h history leaves. After appending h, the MMR has h+1. [Wallet header layout](/workspace/kestrel/docs/spec/wallet-trust.md:102) | Check h’s `history_root` before appending h, then check the staged post-append root and count. Specify `inactive_peaks = 0` throughout. |
| Medium | [Q1](/workspace/kestrel/docs/spec/storage.md:39) | Widths leave the codecs open, and a genesis vector cannot detect every parameter change. | `VariableEncoding<V>` delegates to `V`’s codec. A changed value limit can leave genesis identical. [CW variable alias](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/qmdb/current/ordered/variable.rs#L18-L31) | Pin concrete codecs and genesis inputs, enforce bounds on writes and reads, and check a persisted configuration ID before opening. |
| High | [P1–P3, Y1–Y2](/workspace/kestrel/docs/spec/storage.md:108) | Proof serving and sync lack enforceable work limits and error classification. | One receipt proof rebuilds a whole BMT. CW leaves sync timeouts and retries to the source. [CW sync config](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/qmdb/sync/engine.rs#L148-L164) | Bound bytes, queued work, concurrency, deadlines and retries. Pin receipt inputs across pruning. Reject invalid or expired requests before self-checking locally built proofs. |
| Medium | [Failure handling](/workspace/kestrel/docs/spec/storage.md:147) | The checksum row overstates Commonware’s guarantees. | Signer J4 documents checksum-triggered truncation under open finding F1. [Signer J4](/workspace/kestrel/docs/spec/signer.md:173) | Require a halt on reported corruption and verify the committed storage boundary before reopening for service. Reference F1 explicitly. |
| Medium | [Q6 and S4 pass bar](/workspace/kestrel/docs/design/kestrel-testnet-plan.md:424) | The design still requires historical state proofs, and T1’s 20-member live setup conflicts with consensus admission. | Current serves the live root. W1 requires exactly `n = 3f + 1`. [Consensus W1](/workspace/kestrel/docs/spec/consensus.md:125) | Update the design to require tip state proofs and historical receipt proofs. Preserve the 20-member byte target using signed wallet fixtures and run live consensus at an admitted size. |

**P4.** The two panic branches require inconsistent state under the pinned invariants. A valid nonempty index supplies a cyclic span, and empty-state merkleization sets the commit floor to its own location. Process exit remains **unverified** until the serving task’s panic propagation is tested. [CW empty-state commit](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/qmdb/any/batch.rs#L1447-L1481)

**Missing tests**

- Crash between WAL, QMDB, MMR and tip publication. Check the durable finalize gate with real S4 execution.
- Sync from empty storage, interrupt and resume, then prove the oldest retained receipt. Reject invalid roots, bounds and pins.
- Exercise proof serving across pruning, cyclic absence with one key, and process exit on stored-log inconsistency.
- In T2, assert both the original signatures and the old nonterminal finalization are gone after one hour.

**Anything to simplify**

- Replace V2’s churn count with the rerun requirement. The BMT tree is identical at the two cited revisions.

Vendor verification, the B3 kill-at-finalize-release simulation, the finalization round-trip, and the RFC 10073 vector passed on Linux. S4 results and WSL2 durability remain **unverified**. The checkout is clean.

---

## Owner's instructions (2026-12-10)

Apply every finding above, Codex's missing tests, and V2's simplification.
- **Y1, Y2, Q3–Q4/M2, P1–P3/Y1–Y2 (High):** as Codex's smallest fixes.
- **Q4/M1–M4, Q1, failure row, design and S4 pass bar (Medium):** as Codex's smallest fixes. Live consensus runs at an admitted size (19). The 20-member byte target is kept with signed wallet fixtures. The design asks for tip state proofs and historical receipt proofs, not historical state proofs.
- **O-S1 correction:** do not file the upstream issue. The owner verified against CW `2a4fd93` and current `main`, and Codex agrees: init rejects a non-`Commit` last operation, and merkleize always sets an empty database's commit floor to its own location. Both `exclusion_proof` panics are therefore invariant checks, reachable only through a Commonware writer bug or tampering that passes the checksums, never through disk corruption or network input. Reword the spec and decision 0024, remove the upstream issue draft and the STATUS reminder, and add a test that a panic in the proof-serving task exits the process.
