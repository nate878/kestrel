# M1 PR 2c2 (#63): Codex findings

Prompt: `prompts/reviews/m1-pr2c2-codex-r1.md`. Budget: safety code, 3 rounds.

## Round 1 (commit a95e164), verbatim

**Verdict: reject.** The finalization reader accepts commitments that pinned Commonware rejects, so both handover and restart can accept an unusable AP6 start point.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [finalization.rs:28](/home/nate/kestrel-wt/review/crates/consensus/src/finalization.rs:28) | The reader skips coded commitment validation. | It reads a byte array and extracts the digest. Commonware’s `Finalization::read_cfg` calls `Proposal::read`, which calls `Commitment::read`; that rejects zero shard counts in the embedded `CodingConfig`. The [handover fixture](/home/nate/kestrel-wt/review/crates/execution/src/store/testing.rs:50) leaves all four config bytes zero, yet `finish`, `Wal::init`, and `Wal::get` accept it. [Commonware commitment decoder](/home/nate/kestrel-wt/review/vendor/commonware-consensus/src/types.rs:1120) | Use the typed commitment decoder or reuse its field validation. Encode valid coding configs in fixtures. |
| Medium | [recover.rs:181](/home/nate/kestrel-wt/review/crates/execution/src/store/recover.rs:181) | AP6 can return a different block’s finalization at the parent height. | Selection checks height and kind. With QMDB already at the boundary root, recovery never compares that entry’s digest with `header.parent`. A kind-1 entry for a sibling of X can pass its own digest check and be returned. | Require the synced parent’s digest to equal `header.parent` and return corruption on mismatch. |
| Medium | [config.rs:108](/home/nate/kestrel-wt/review/crates/execution/src/state/config.rs:108) | The configuration ID omits `FINALIZATION_MAX`. | The WAL codec reads with this bound, but the ID hashes no corresponding field. Tightening it alone leaves the ID unchanged, contrary to decision 0036. | Hash a numeric field derived from `FINALIZATION_MAX` and regenerate the vector. |

The proposal order, digest offset, certificate encoding, and full consumption match the pin. **315,627 bytes is a valid upper bound** for 127 members. The reader checks total length before decoding, and the certificate checks counts and remaining bytes before allocating signatures. All WAL fields have codec bounds. Commonware buffers the outer frame before applying them, so the inherited 2 MiB write limit is not a frame-read cap.

For valid WALs, open returns X at the tip and at the parent height, then returns `None` after pruning. `finish` rejects wrong-digest, empty, and oversized inputs before writes and before installing the configuration ID. I found no active use of 403 or `BLOCK_BYTES` and independently reproduced the new configuration-ID vector. The wallet uses the shared size cap. End-to-end AP6 startup and test execution are **unverified**.

**Missing tests**

- Compare both decoders on a typed finalization with a zero shard count and assert handover refuses it.
- Assert X’s finalization after reopening at X+1, and reject a synced entry for a different block at that height’s parent.
- Assert changing only the finalization cap changes the configuration ID.
- Exercise `Wal::get` directly with a wrong-digest or oversized finalization.
## Round 1 responses

Each finding was checked against the code and the pinned source before it was fixed. Each fix was test-first: the new test failed before the change.

| # | Severity | Finding | Verified | Fix | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | High | The reader skips the coded commitment's validation | **Yes.** CW's `Commitment::read` decodes the embedded `CodingConfig`, two `NonZeroU16`s, and refuses zero (vendored `types.rs:1120-1140`). The reader took the 100 bytes raw, and the store's fixture had a zero config. | Process rule 1: `finalized_block` now decodes with CW's own `Finalization::<Scheme, Commitment<_, ReedSolomon<Sha256>, Sha256>>` decoder. The block type is an uninhabited stand-in, since the decoder needs only its digest type. `commonware-coding` moves from a dev to a normal dependency of `kestrel-consensus`; `Cargo.lock` is unchanged. The fixture encodes one minimum and one extra shard. Test: `malformed_finalization_names_no_block` gains "zero shard counts". | None: CW's decoder replaces the hand-written one. |
| 2 | Medium | AP6 can return another block's finalization at the parent height | **Yes.** With the state at the boundary, nothing compares the parent entry's digest with the tip's parent. | A synced entry at the boundary's parent must be that parent, or open is corrupt. Test: `synced_parent_of_another_block_is_corrupt`. `handover_opens_at_x` now also checks the finalization after the reopen at X + 1. | One check added. Nothing could be deleted: the AP6 accessor needs it. |
| 3 | Medium | The configuration ID omits `FINALIZATION_MAX` | **Yes.** | `max_finalization` joins the ID's fields; `qmdb_config_pinned` mutates it. The vector is regenerated, and the storage spec's ID description names it. | One field added, as the ID requires for every read bound. |

**Missing tests:**
- `Wal::get` shares `logged` with `Wal::init`, which decodes every entry at open (`disk.rs:163-178`). So a frame `get` would refuse has already been refused at init: `wal_entry_kinds_decode_strictly` covers both.
- An oversized finalization is refused by the codec's range bound at init, like every other WAL field.
