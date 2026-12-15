# Upstream issue draft: qmdb sync `serve` does not tell "not held" from a store failure

For the owner to file on `commonwarexyz/monorepo`; not filed. Codex found the gap in two rounds of reviewing Kestrel M1 PR 8a (#103; `prompts/reviews/m1-pr8a-codex-findings.md`). Kestrel's workaround: the server checks a request against its own record of servable sizes before calling `serve`, and treats every error after that check as a local failure (decision 0053, owner 2026-12-15).

---

**Title:** storage/qmdb/sync: `Source::serve` should report a request for data the source does not hold separately from a storage failure

**Body:**

Version: v2026.11.0 (`2a4fd93`).

**Context.** A sync server answers peers' `Request`s with `Source::serve` (`storage/src/qmdb/sync/source.rs`). A peer chooses `size` and `start`. If the request names data the server does not hold, the server should give no answer and let the requester ask another peer. If the server's own store fails or is corrupt, the server should stop. The returned error cannot tell these two cases apart.

**What happens.** `serve` for `authenticated::Journal` (and `any::Db`/`current::Db`, which delegate to it) returns `qmdb::Error<F>` in both cases:
- **A peer's request for data the server does not hold:**
  - `Merkle(RangeOutOfBounds)` for a size past the log;
  - `Journal(ItemPruned)` or `Merkle(ElementPruned)` for a pruned start or commit;
  - `NotCommitBoundary` for a size whose last operation is not a commit (`qmdb/mod.rs:333-345`);
  - `HistoricalFloorPruned`.
- **A local failure:** `DataCorrupted` (`qmdb/mod.rs:299-306`), `Journal(Corruption | ChecksumMismatch | …)`, `Runtime`, and `Journal(ItemOutOfRange)` from an internal offsets reader after the size check.

Some variants are ambiguous. `NotCommitBoundary` is normal for an arbitrary historical size, but at the log's own size it means the last commit is missing, which is corruption. `ServeError` (`qmdb/sync/error.rs:11-17`) only wraps the database error. A caller cannot check a request beforehand either, because `current::Db` has no public read of a single operation, and `ops_historical_proof` applies the same commit-boundary check (`current/db.rs:474-489`, `any/db.rs:510-552`).

**Effect.** A server must either drop every error, which hides corruption, or stop on some errors a peer can cause, which lets any peer stop it. Sorting by error kind is fragile and changes with upstream errors.

**Expected.** `serve` reports separately:
- the request names data this source does not hold or cannot prove: a size past the log, a pruned start, operation or node, a size that is not a commit boundary, or a start below the floor at that size;
- every other error, a failure of the source itself.

**Suggested fix.** Check the request against the source's bounds and the operation at `size − 1` first, and return a new `ServeError::NotHeld` (or `qmdb::Error::NotHeld`) carrying the reason. Reserve `Database(..)` for errors after those checks pass. A size equal to the log's own size whose last operation is not a commit stays `DataCorrupted`.
