# M1 PR 9a: Codex findings and rulings

## Spec round 1 (of 2): approve with fixes, with 3 Mediums and 2 Lows

| Finding | Ruling |
|---|---|
| M: K5 and K6 leave UNBOUND behind. | **Fixed:** K5 step 1 removes UNBOUND with KEY in the same write. New test `rotate_key_from_unbound`. |
| M: a restored unbound marker proves no signing history. | **Fixed:** "it has never signed" is deleted from K1 step 0. K8 runs only in provisioning, on the record K7 made there, with the chain ID of the genesis that names the key. AR3 now lists an unbound record restored and bound again outside provisioning. |
| M: K8's exact-match no-op can leave one stale copy. | **Fixed by deletion:** K8 has no rerun case. An interrupted provisioning is discarded whole (network D2), so `bind` is refused on any record but KEY with UNBOUND. `bind_crash_at_each_sync` checks that the record reads back as unbound or bound, never mixed. |
| L: the state predicates overlap. | **Fixed:** "KEY alone" in the state list and in K1 step 2. Open checks UNBOUND's corruptions before a missing record. K1 step 2 is kept: deleting it would lose automatic retirement, as Codex notes. |
| L: the proofs and references lag the rules. | **Fixed:** network D1 points to K7. K7's and K8's syncs are left out of P1 and T1, which crash a running voter; provisioning's interruption is discarded and proved by `interrupted_init_leaves_nothing`. The README's no-import invariant comes with Task 2. |

## Spec round 2 (of 2, the last): approve with fixes, with 2 Mediums and 1 Low. Fixed, not re-reviewed.

| Finding | Ruling |
|---|---|
| M: K8's caller restriction is unenforced by the planned API. | **Fixed:** `bind` exists only on the `Provisioned` handle that `provision` returns, so `Record::open` cannot bind. It is proved by the `compile_fail` doctest `reopened_record_cannot_bind`. The plan's D-1 and Task 2 interfaces are updated. |
| M: the proofs miss K7's crash cuts, and the sim's K6 fixture uses the queued draw. | **Fixed:** new test `provision_crash_at_each_sync`, and `every_write_survives_one_damaged_copy` is extended to K7 and K8. The plan's Task 3 adapts `s5_power_loss/record.rs`'s K6 case. |
| L: the table, the API wording and the rollback test lag the rules. | **Fixed:** UNBOUND is removed by K8 or K5. K7 scopes the secret to the in-process signing key K1 step 6 hands the engine. AR3 now says "Three cases". T5 (b) adds the unbound restore, which stops at step 0. |

## Code round 1 (of 3): approve with fixes, with 3 Mediums and 1 Low

| Finding | Ruling |
|---|---|
| M: secret copies lack zeroization (`.to_vec()` into `Metadata`, K6 alike; CW's encode buffers; the sim's draw queue). | **No change.** The `Vec` handed to `Metadata` is the map's own copy, not a transient one. The zeroizing original is dropped zeroized. The README invariant already states that CW's `Metadata` keeps KEY's value in its map and encode buffers while the record is open. Zeroizing CW's buffers would need a Commonware patch for no gain on this threat model: an attacker who can read the process's memory can read the open record. The sim's queue is test-only. |
| M: the one-sync checks can pass without proving the first write landed. | **Fixed:** `stopped` asserts exact states at 0, 1 and 2 syncs, that the key held is the one exported, and whether K1 returns `Vote`. Provision: missing, then unbound, then unbound. Bind: unbound, then bound and votes, then bound and votes. |
| M: the sim skips the approved pre-genesis ordering. | **Partly fixed:** each member's record is now provisioned and bound before its store is created. The run's genesis is still built from the committee's seed keys, and `provision_record` asserts that K7 drew exactly those keys. That K7's exported keys are what genesis is built from is init's property, proved in 9b-2 (`init_provisions_then_binds`). Building the sim's genesis from handles would mean reordering `Coded::new` around the network setup, for no extra coverage. |
| L: the unknown-key test exercises a malformed UNBOUND. | **Fixed:** it uses key 4. |

## Code round 2 (of 3): approve with fixes, with 1 Medium and 1 Low

| Finding | Ruling |
|---|---|
| M: K6's recovery between its two syncs has no direct test. | **Fixed:** `rotate_key_crash_after_first_sync` stops after the replacement's first sync. Reopened, the record holds the fresh key, bound and unvoted. Named in K6's "Proved by". |
| L: the crash test checks a weaker startup verdict than its comment claims. | **Fixed:** `stopped` returns K1's exact verdict: `Unbound`, `Vote` with the exported key's public key, any other verdict, or a missing record. |

## Code round 3 (of 3, the last): approve with fixes, with 1 Medium and 1 Low. Budget used; fixed, not re-reviewed.

| Finding | Ruling |
|---|---|
| M: a stale `Provisioned` handle could write a retired key back as bound, if a second handle opened the record meanwhile ("pinned CW deterministic storage permits both handles"). | **Not reproducible; a regression test was added.** CW's `Storage` contract allows one handle per blob, and a second open while one lives is `BlobAlreadyOpen` (`runtime/src/lib.rs:760-767`). The deterministic runtime enforces this (`deterministic.rs:1786`), as the file backends do. `Metadata` holds both blobs open, so `Record::open` fails while `Provisioned` lives. `record_cannot_open_while_provisioned` proves it, then binds. No new mechanism: Commonware already gives the exclusivity. |
| L: K7's crash checks omit the key's identity. | **Fixed:** every successful reopen in `stopped`, and in the damaged-copy test, asserts that the stored key is the one K7 exported. |
