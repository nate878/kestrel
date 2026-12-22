# M2 PR 1e: Codex findings and responses

Round 1. Output: `m2-pr1e-codex-r1-output.md`. Verdict: reject, 2 Highs. Both are fixed, with Commonware's own mechanism for the first.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | Export and `node start` could both proceed for one key: no shared lock, and the cleanup unlinked `.hold`. | Yes. | **Fixed, Commonware first:** the export takes CW's storage hold (`storage/hold.rs`: an exclusive lock on `.hold`, never deleted) with `try_lock`. A running node is refused. A start that begins during the export waits on that hold, then re-checks `moved` inside the runtime (the runtime takes the hold in `start`, before the closure runs) and stops. `.hold` is kept. Tests: a locked `.hold` is refused; live, an export while node 3 ran was refused. **Rule added:** `node start` checks `moved` under the hold. No new mechanism. |
| 2 | High | An archive written under `node-<i>/signer/` was deleted by the same export. | Yes. | **Fixed:** the destination's resolved parent must lie outside the node's directory. Tested. |
| 3 | Medium | The allowlist misses starts that stopped before marshal. | Yes, in principle. | **Answered:** such a start never voted. A vote is journaled under `voter-*` before it leaves (hard rule), and that is refused. Moving a node that never voted is what the exception allows. A node whose runtime files were deleted by hand is outside the ruling. |
| 4 | Medium | An existing output or a crash could strand a marked source without an archive. | Yes. | **Fixed for ordinary errors:** the output file is created (exclusively) before the marker, so an existing or unwritable output fails with nothing changed (tested). A failed write after the marker says so and keeps the files. **Accepted:** a crash between the marker and the synced archive strands the source. On a devnet, the fix is a new devnet. Marker-first is what keeps the key from running twice. |
| 5 | Medium | Import accepted archives no export makes. | Partly. | **Fixed:** these are refused before creation (tests):
  - a genesis file name other than `genesis`;
  - a loopback target;
  - a name used as both file and directory;
  - no `signer/` record.

  **Not added:** cross-checking the signer key against the committee. `node start` does that (`committee_matches`, K1) before it votes. |
| 6 | Medium | The export followed a symlinked `node-<i>`; the byte cap applied after each read. | Yes. | **Fixed:** the node path must be a real directory. Each file is bounded by its length before reading, and by the remaining budget while reading. |
| 7 | Low | The wallet import's 4 MiB in the spec became 16 MiB. | Yes. | **Fixed in the spec:** one 16 MiB cap for either kind of export. |
