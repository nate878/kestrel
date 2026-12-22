# M1 PR 5a: Codex findings

## Round 1 (reject; `m1-pr5a-codex-r1.md`, output `m1-pr5a-codex-r1-output.md`)

| # | Severity | Finding | Verified | Action |
| --- | --- | --- | --- | --- |
| 1a | High | One damaged copy after K5 step 1 can bring the retired key back. | Yes. CW `metadata/storage.rs:232-242` resets a copy that fails its checksum and adopts the other. If a stop between K5's two syncs is followed by damage to the newer copy, the older KEY+BINDING opens. K1's own triggers are durable and retire again; `rotate-key`'s (operator) trigger is not. The same fallback can roll BINDING back after K3 (with a lost journal, K1 step 6 misses it). This is F1's class: CW cannot tell a torn sync from later damage. | Owner decision (2026-12-13): option (a), decision 0040 D-4. Every record write syncs twice, replacing K5's own second sync; the residual (a stop between the two syncs, then damage to the newer copy) joins F1, whose upstream fix must cover `Metadata`'s fallback. Test `every_write_survives_one_damaged_copy`, red first (provisioning's single sync fell back to an empty record). |
| 1b | High (part) | A lost record can open empty: a stray blob, or two empty copies. | Yes: `holds_blob` accepted any blob, and CW loads a zero-length copy as an empty valid one. | Fixed: `open` accepts only `left` and `right` and needs one non-empty copy (`create`'s first sync writes one). Test `open_refuses_stray_or_empty_blobs`, red first. |
| 2 | Medium | An oversized value is `Error::Metadata`, not `Corrupt`; CW's loader keeps the last of two duplicate keys. | Yes. Both errors stop the node; a checksummed copy holding a duplicate key needs damage that passes CRC32. | Test `oversized_value_stops`. Duplicate keys: CW's, noted under F1. |
| 3 | Medium | CW panics (`checked_add(...).expect`) on a checksummed version at `u64::MAX`. | Yes (CW `storage.rs:126`, `383`). A panic stops the node (`catch_panics` false); it needs damage that passes CRC32. | No change; noted for the upstream F1 issue. |
| 4 | Medium | Zeroization is incomplete: CW holds KEY's value as a plain `Vec` and reuses encode buffers. | Yes. Already the PR's documented residual. | No change: needs a CW codec change; README states it. |
| 5 | Low | `new_key` draws before checking `Closed`. | Yes. | Fixed: it checks the handle first. |
| 6 | Low | K5 step 3 order: the removed value is dropped before the first sync. | Yes; dropping earlier is stricter than the spec's order. | No change. |
| — | Tests | Partial remnants; an interrupted rotation stopped before its own sync. | Yes: `[7; 64]` could hide a partial remnant. | Secret now has no repeated byte, and `contains` looks for any 8-byte window. New test `rotation_after_interrupted_retirement_runs_step_2_first`. |

Concurrent provisioning: `devnet init` provisions each node once, in its own staging directory (network D2); no change.

## Round 2 (reject; `m1-pr5a-codex-r2.md`, output `m1-pr5a-codex-r2-output.md`)

D-4 is confirmed in CW: a replace marks both copies modified, an insert or removal sets `key_order_changed`, and a reopen sets it to `next_version`, so the second sync always rewrites the other copy.

| # | Severity | Finding | Verified | Action |
| --- | --- | --- | --- | --- |
| 1 | High (the same spot as round 1's 1b) | A sole non-empty copy that fails its checksum, beside an empty or absent copy, opens as an empty record (K1 step 1: run without voting), not `Missing`. | Yes. CW `metadata/storage.rs:164-183` loads a zero-length copy as valid and empty, and `232-242` resets the invalid one. On a provisioned validator both copies always hold bytes (`create` writes one, and the first `new_key` write the other), so this needs one copy lost and the other damaged. The outcome is a node that does not vote, not a double vote. | Stopped under process rule 3; owner decision (2026-12-13), decision 0040 D-5: voting is decided by configuration, and K1 step 1, the empty-record state and `Startup::Observe` are deleted. A voter whose record is missing, lacks a copy, or is empty stops (`Missing`). Round 1's zero-length check is dropped; open-never-creates and the stray-blob check stay. Test `open_refuses_a_lost_or_damaged_record`, red first. |
| 2 | Medium | K5's crash text says "during or after step 1's write", but a stop *during* the first sync leaves the old record. The removed value is zeroized before the first sync. The failure table still says a missing record retires, where D-2 stops the node. | Yes. | Fixed: K5's crash text (before and after the first sync), step 2 states when the removed value is zeroized, and the failure table splits a lost record (stops) from a lost journal (retires). |
| 3 | Medium | `every_write_survives_one_damaged_copy` takes its expected state from the handle under test; K3 is not covered. | Yes for 5a. K3 is covered in 5b (`binding_survives_one_damaged_copy`, asserted independently). | Fixed: the expected record is stated in the test; `retired_key_absent_from_both_copies` also checks the raw copies before any reopen. |
| 4 | Low | `Error::Rng` drops its cause; a generation failure is labelled as an invalid stored key. | Yes. Both runtime contexts' generators are infallible. | Fixed: `Error::Rng` keeps its cause, and `Error::Generate` labels a generation failure. |

The version panic (round 1 #3, 5b round 1 #3) is added to the upstream issue draft (`docs/spec/consensus.md`, draft 1), per the owner.

## Round 3, the last (approve with fixes; `m1-pr5a-codex-r3.md`, output `m1-pr5a-codex-r3-output.md`)

Codex confirms D-5 at the pinned CW: no partition, one absent copy, two empty copies, and a bad copy beside an empty one all give `Missing`; a stray blob gives `Corrupt`; `create` then `new_key` provisions, and `create` alone reopens as `Missing`.

| # | Severity | Finding | Verified | Action |
| --- | --- | --- | --- | --- |
| 1 | Medium | Open can change blobs before it fails: CW's `init` truncates a damaged copy (`storage.rs:232-242`), and the runtime can rewrite a torn blob header. | Yes. The damaged bytes are unreadable either way; this loses them for diagnosis only. | No code change (it needs a CW open that reports before repairing). Added to the upstream issue draft. Test `provisioned_record_missing_a_copy_stops_unchanged` shows that the missing-copy case changes nothing. |
| 2 | Medium | CW-reported corruption comes back as `Metadata`, not `Corrupt`. | Yes. | Fixed: `init`'s `Corruption` maps to `Corrupt` with CW's detail. Tests `both_copies_damaged_is_corrupt` and `oversized_value_stops` (now asserting `Corrupt`), red first. |
| 3 | Medium | Network D2 still said a lost record retires; K5 promised the old contents until the first sync returns. | Yes. | Fixed: D1 and D2 (every devnet node votes; a lost or damaged record stops, a lost journal retires), and K5 (either state while the first sync is in flight). T5's snapshot prerequisites are left for S5's T5 drill, which writes them. |
| 4 | Low | The plan's live instructions keep `Observe` and the old numbering. | Yes. | Fixed in 5b, which owns the plan's Task 3 and PR 6's requirements. |
| 5 | Medium | The version panic. | Yes. | Upstream (draft updated in round 2's fixes). |

Round budget for safety code used (3 of 3); no further round.
