# M1 PR 9b-2: Codex findings and rulings

## Round 1 (of 1, the budget): reject, with 2 Highs, 4 Mediums and 1 Low

Verbatim in `m1-pr9b2-codex-r1-output.md`. The Highs are fixed test-first. No further round runs (process rule 4); what is left is for the owner.

| Finding | Ruling |
|---|---|
| H: signer records readable by other users (CW's storage creates files with default modes; umask 022). | **Fixed:** init creates the staging directory (and so the devnet) with mode 0700, and the rename keeps it. Test `devnet_dir_is_owner_only` (fails before the fix under umask 022). Not done: a mode check in `node start`, or CW-level file modes; the journal and stores of a devnet node all live under that directory. |
| H: an interrupted init leaves a startable staging directory; concurrent inits share it. | **Fixed:** each init stages in its own `.<name>.staging-<pid>` and removes earlier ones; `Devnet::node` refuses any directory marked `.staging-` (`config::STAGING`). Test `staging_is_not_startable`. Two inits racing on one destination: the second rename onto a non-empty directory fails. |
| M: `recent` could exclude a responsive node whose tip did not move. | **Fixed:** an equal height refreshes the tip's time. Not done: confirming the anchor with every live node before sending; a node's lowest recent tip is used, and V2's window is 10 minutes. |
| M: any tracked peer could consume an outstanding id; nonce arithmetic unchecked. | **Fixed:** a reply counts only from the node asked; the committed count and the window use checked and saturating arithmetic. |
| M: step 4 does not establish C2's queue bound. | **Answered:** C2's bound is CW's receiver capacity under Kestrel's configuration, proved by `queues_within_c2` (9b-1) on the real networks. Step 4 shows liveness and bounded memory under a flood on real transport (the clause's "process memory is measured separately in characterization"). Receiver-side drop counts would need the node's metrics exposed: **Owner (2026-12-15):** the clause says only this (network C2, changelog); the queue bound rests on `queues_within_c2`. No drop counters now; PR 10 may add them if its measurements need them. |
| M: child failures and stale evidence can pass the smoke. | **Fixed in part:** step 2's baseline is now taken from the others' reports 12 s after the restart, so it is above anything node 3 had stored; step 3 already requires transfers committed after the restart (the load's log is emptied first); step 4 fails if any node is not running. `devnet.sh` still waits on all children with a bare `wait`, so a node that dies stays dead with its log (an interactive runner). |
| L: test gaps (sizes exercise only `admits`; the binding tuple). | **Answered:** a full init per size would provision up to 19 nodes per test; sizes 4 is exercised end to end. `init_provisions_then_binds` starts each node as a voter through K1, which checks the record's chain; the (c, 0, 0) tuple itself is signer K8's unit test `bind_writes_binding_once`. |

## Narrow fix check of the two Highs (owner, 2026-12-15; not a round)

Prompt `m1-pr9b2-codex-fixcheck.md`, verbatim answer `m1-pr9b2-codex-fixcheck-output.md`: **not verified.**
- **Owner-only directory:** holds for one init (0700 before any write; the rename keeps it; the test fails without the mode). But a concurrent init's cleanup can delete the staging root, and CW's storage then recreates it with the default mode (CW `runtime/src/storage/hold.rs:58`).
- **Per-init staging:** paths are distinct per process, but `remove_stale_staging` matches only the prefix, so it can delete another init's live staging, and a rename racing that deletion can leave a half-written devnet. `Devnet::node` refuses relative and trailing-`/` paths but not a symlink to a staging directory.
- **Ruling:** both gaps are in the round-1 High's own spot (concurrent inits), so process rule 3 applies: no further patch; a simpler design goes to the owner (STATUS).
- **Owner (2026-12-15):** the marker-file init is approved (decision 0054): init creates `dir` with one exclusive, owner-only `mkdir`, writes `init-unfinished` first and removes it last; `Devnet::load` (so `node start`, and the wallet) refuses a directory holding it; an interrupted init is removed by hand. The staging names, `remove_stale_staging`, the rename and `config::STAGING` are deleted. Tests `interrupted_init_is_refused` and `concurrent_inits_one_wins` (new), `devnet_dir_is_owner_only` (kept). The symlink case no longer applies: the marker is inside the directory, whatever path reaches it.

## Narrow fix check of the marker-file init (owner; not a round)

Prompt `m1-pr9b2-codex-fixcheck2.md`, verbatim answer `m1-pr9b2-codex-fixcheck2-output.md`: not verified, no High.
- **A start racing an init** could see no marker before init's `mkdir` and read `devnet.json` later: **fixed**, `Devnet::load` checks the marker after reading the configuration, which init writes after the marker and before removing it.
- **A crash between `mkdir` and the marker** leaves an empty directory: it has no `devnet.json`, so it never loads, and init refuses it; D2 now says "empty or marked".
- **Another actor deleting the directory during init** (CW's storage would recreate it): answered, out of scope; only its owner can, and that user is running the init.
- **Tests:** `concurrent_inits_one_wins` can pass under serial scheduling, and `devnet_dir_is_owner_only` passes trivially under umask 077: answered; the default and CI umask is 022, and exclusivity is `mkdir`'s own guarantee. No more checks run.
