# M1 PR 9c-1: Codex findings and rulings

## Spec round 1 (of 2): reject, with 2 Highs, 3 Mediums and 1 Low

Verbatim in `m1-pr9c1-codex-spec-r1-output.md`. All fixed in the spec.

| Finding | Ruling |
|---|---|
| H: the genesis header is a pin X1a omitted. | **Fixed:** X1a derives `chain_id`, L, the committee and the genesis header from the genesis body, as a node does (protocol P5). |
| H: a selector change or a same-path re-init can mix chains; old proofs would need their old pins. | **Fixed:** each command reads the selector once and pins that devnet for its run (X1a, `selector_change_mid_command_ignored`); on a reset the wallet keeps nothing of the old chain (X1c, unlike X1), so no old pins are needed. |
| M: no R, B or C leaves startup ambiguous. | **Fixed:** X1b: no network state, no A3–A6 or C1–C6; E4 and C5's same-height alarm apply. |
| M: the feature check proves resolution only. | **Fixed:** the selector's writer and reader are compiled only with the feature (X1a); `no_feature_ignores_selector` runs a build without it against a populated selector. |
| M: 19 nodes against B2's 8; per-`HOME` storage cannot enforce D-7. | **Fixed:** nodes 0–7 in order, or `--node <i>` (X1a); the lock is on the devnet's client key 1 file, shared across `HOME`s (X1d), tested with two processes. CW's storage hold is private and waits, so it is not used. |
| L: output coverage underspecified; a duplicate gate sentence. | **Fixed:** X1d names the text line and the JSON field, prompts and early errors included; the duplicate is removed. |

## Spec round 2 (of 2, the budget): reject, with 1 High, 3 Mediums and 1 Low

Verbatim in `m1-pr9c1-codex-spec-r2-output.md`. Round 1's genesis derivation, node cap and duplicate are confirmed fixed. The High is in round 1's High's spot (the selector and a re-init), so **process rule 3 applies**: nothing below is applied, and no round 3 runs. For the owner.

| Finding | Proposed ruling (not applied) |
|---|---|
| H: reading the selector once still races a re-init at the same path while genesis, `devnet.json` and key 1 are opened separately. | **Simpler design, for the owner:** only the genesis file is trusted. X1a reads it once, and the command's chain is its `chain_id`: the store, every verification and every output are that chain's. `devnet.json`'s nodes and the client key only choose whom to ask; a node is never trusted (A1), so a mix from a newer devnet fails verification or the connection, and shows nothing as verified. One line replaces the generation capture Codex suggests. With #110's proposed init (an exclusive `create_dir`, a marker until init finishes), a half-made devnet is refused outright. X1c adds: the new anchor and the empty index commit (W2) before any output. |
| M: A5 still reads W1 key 1 at startup. | X1b: "a devnet build skips A5 and checkpoint handling"; test `devnet_starts_without_network_state` (key 1 absent). |
| M: the graph check proves feature resolution, not the artifact. | `release_has_no_devnet` also runs the release binary against a populated `~/.kestrel/devnet` and checks it neither reads nor writes it. |
| M: two processes do not prove cross-`HOME` exclusion. | The lock is on the devnet's own `clients/client-1.key`, not under `HOME`; `second_wallet_command_refused` runs the two processes under different `HOME`s. Kept in X1d (the wallet's rule), not network D1. |
| L: label scope; a duplicate changelog summary. | X1d names help, parse errors and prompts; the changelog line is shortened. |

**Owner (2026-12-15; decision 0054):** genesis-only trust approved, with the wallet also refusing a devnet holding `init-unfinished`; round 2's three Mediums and the Low approved as proposed; no third spec round. Applied: X1a (genesis only, once per command; the marker refused; `release_has_no_devnet` runs the binary), X1b (the node list and client key only choose whom to ask), X1c (no network state, A5 skipped), X1d (the reset commits before any output), X1e (labels, help and parse errors included; the lock tested under two `HOME`s). The round-2 split into five rules is numbering only.

## Code round 1 (of 3): reject, with 2 Highs, 6 Mediums and 1 Low

Verbatim in `m1-pr9c1-codex-r1-output.md`. Codex confirmed E4's quorum path, the fixed rng under V5, the alarm-after-evidence reading (C2's authenticate-before-conflict) and X1d's reset before `open` returns.

| Finding | Ruling |
|---|---|
| H: a new objects directory's entry is never synced. | **Fixed:** `create_durably` creates each missing directory and syncs its parent before any object is written. No fault-injection test: the sync is on std's file API, outside the runtime's storage. |
| H: a cancelled `commit` exposed the staged chain state and index. | **Fixed:** they are published only after the Metadata sync returns; a cancelled sync also leaves the store refusing further commits (the Metadata handle is gone). |
| M: genesis roots unchecked. | **Fixed in part:** `Pins` also checks the empty transaction and receipt roots. The state and history roots need the genesis state: the CLI derives the header with a store (protocol P5), in 9c-3. |
| M: the finalization decode uses the global cap, not the committee's size (B1). | **Answered:** allocation is bounded by `FINALIZATION_MAX` (315,627 bytes) before decoding; the verifier then refuses a signer bitmap of another size (V5). The per-committee cap would be a second decoder configuration for the same bytes. |
| M: CW's `Metadata` panics on a version overflow from checksum-valid disk state. | **Answered:** a pinned CW panic stops the process (root `CLAUDE.md`, decision 0047), and the overflow needs 2⁶⁴ syncs. Not patched. |
| M: recovery accepts impossible encodings. | **Fixed:** chain state and index must both be present or both absent; an absent balance must be zeros; the index must be strictly ascending. |
| M: P1 counted repeated node identities. | **Fixed:** `first_verified` dedups before trying; `bad_node_skipped` lists a node twice. |
| L: the time check ran after evidence for higher candidates. | **Fixed:** a higher candidate's time is checked before E2. |
| M: test gaps. | **Fixed in part:** `accept_requires_epoch_of_committee` adds a well-formed epoch-1 header with epoch-0 evidence (fails with the guard removed); duplicate nodes as above. Commit cuts: `uncommitted_object_deleted` covers an object written before the sync; a cut inside CW's sync is CW's two-copy guarantee. |

## Code round 2 (of 3): reject, with 1 High and 5 Mediums; process rule 3 applies

Verbatim in `m1-pr9c1-codex-r2-output.md`. Confirmed fixed: the cancelled-commit publication, the paired keys, zero absent balance and ascending index, P1's dedup, the transaction and receipt roots, time before E2. The High is in round 1's High's spot (object-directory durability), so **process rule 3 applies: nothing below is applied, and no round 3 runs.** For the owner.

| Finding | Checked | Proposed ruling (not applied) |
|---|---|---|
| H: a committed index can still lose its objects directory (`create_durably` skips an existing directory, so a retry after a failed parent sync skips the barrier; it stops at the first visible ancestor). | Holds. | **Simpler design (below):** no object files. |
| M: an interrupted sync leaves a readable snapshot that may differ from disk. | Holds: reads still answer after a failed or cancelled `commit`. | `commit(self, change) -> Result<Self, Error>`, as CW's journals do: an error or a dropped future destroys the handle, and the command stops. Deletes the `Option` and its "an earlier sync failed" check. |
| M: a Metadata copy holding only an unexpected key opens as fresh. | Holds. | Accept only no keys, or exactly keys 2 and 3. |
| M: recovery loads an anchor E4 would refuse (a hash-consistent bundle with a foreign header or no finalization; `4 + len` can overflow on 32-bit). | Holds. | On open, the stored bundle goes through `Anchor::accept` from the genesis anchor (E1, E2), the code already there; the length is read checked. |
| M: the finalization decode uses the global cap, not the committee's. | Holds: wallet-trust's reply check 1 says `Finalization::max_encode_size` for the verifying committee before decoding. Round 1's answer contradicted the spec. | Check the committee's `max_encode_size(n)` before decoding. |
| M: `Pins` leaves the empty history root unchecked. | Holds: an empty MMR's root needs no genesis state. | Check it with execution's history hasher. |

### Simpler design for the store (spec W1–W3; storage format, for the owner)

**Objects in a CW journal instead of files.** A CW contiguous variable `Journal`, partition `wallet-objects`, beside the `wallet-trust` Metadata in the same runtime storage. CW then owns every directory and file sync (one owner per data).
- **W1:** the index (key 3) lists (kind, journal position, SHA-256) per object; no object files.
- **W2:** append the new objects, sync the journal, then sync the Metadata. The Metadata sync stays the one commit point.
- **W3:** open the Metadata first, then the journal with `Journal::init_at_most(count)`, CW's own way of durably discarding a suffix never committed; each indexed object must decode and match its hash.
- **X1d:** the reset commits an empty index (count 0), so the same `init_at_most(0)` discards the old chain's objects.
- **Deleted:** the objects directory and every `std::fs` call in the store, `create_durably`, the temporary file and rename, the directory syncs, the stray-file cleanup, and the `objects_dir` parameter. **Added:** one journal and its `init_at_most`.
- **Rejected:** objects as Metadata values. Metadata rewrites its whole value on every sync, and a self-contained proof carries a finalization (about 10–50 KB on the devnet), so each commit would rewrite every proof ever saved.

**Owner (2026-12-15; decision 0054):** the journal design and all five Mediums approved as proposed, after confirming CW's journal crash behaviour (decision 0054 cites the lines). Applied test-first:
- `verify_finalization_bounds_by_committee` (consensus; failed first: 315,484 bytes allocated against the 4-member bound of 10,080);
- `pins_check_the_genesis_header` gains the history root (failed first), and `empty_history_root_matches_execution` checks it against a fresh execution history MMR;
- `unexpected_key_is_corrupt` and `stored_anchor_rechecked` (failed first: `Fresh` and `Resumed`);
- the store on CW's journal: `uncommitted_object_discarded`, `damaged_object_is_corrupt` (a truncated and a tampered data blob), `reset_discards_old_objects`. Control: with `init_at_most` replaced by `init`, four store tests fail.
- `commit(self, ..) -> Result<Self, _>`: a failed or cancelled commit leaves no store to read (by construction). The anchor bundle is the fixed-size header then the finalization, with no length prefix.

## Code round 3 (of 3, the budget): approve with fixes, no High

Verbatim in `m1-pr9c1-codex-r3-output.md`. Codex confirmed the journal and Metadata order keeps the last durable state across a power cut under pinned CW's crash model, X1d's empty index before the capped open, `commit(self)`, exact decoders, no disk-reachable Kestrel panic, and `load_anchor`. All fixed; no further round (budget used).

| Finding | Ruling |
|---|---|
| M: some W3 damage stops as `Error::Journal` (CW's `Codec`, `Runtime(BlobCorrupt)`, `ItemPruned`); `size()` can equal the count with a missing prefix. | **Fixed:** recovery maps every journal error but the machine's I/O failures to `Corrupt`, and requires `bounds() == 0..count`. Test `structural_damage_is_corrupt` (a damaged blob header, a missing data blob, emptied offsets; failed first on the header case). |
| L: the B1 test passes with the early check deleted. | **Fixed:** a well-formed four-member finalization padded past its bound is refused with zero bytes allocated. Control: with the check removed it allocates 7,453 bytes and fails. |
| L: the discard tests read only the capped view. | **Fixed:** both reopen the raw journal uncapped and check its end; the suffix test also checks the anchor and balance. |
| L: W1–W3 leave the devnet layout implicit. | **Fixed:** W1 gives key 2's 186 bytes, key 3's entries and the object bound; W3 says a cut in the Metadata sync recovers one whole copy, and that X1d's reset is the one discard of committed objects. |
