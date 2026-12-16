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
