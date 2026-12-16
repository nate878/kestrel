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
