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
