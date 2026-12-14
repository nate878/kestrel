# 0044: marshal keeps at most 16 certification gates (Patch 7; F6's O5)

Date: 2026-12-14
Status: accepted (owner, 2026-12-14: option (b), the root-cause fix, after 6b's Codex round 4)

## Context
- **O5:** CW's coded marshal keeps a deferred verification alive after Simplex drops its own verify receiver, so that `certify` can use the result. The gate leaves only when a certification claims its round, a finalization passes it, or its epoch retires. During a finality stall, every verified view that is not certified keeps its task, its block and the application's work alive.
- **Four Highs:** it drew a High in 6a's round 3 and in 6b's rounds 1, 2 and 4. Each Kestrel-side fix bounded the application's work per waiting verification, never their number.
- **The owner chose the root cause:** a minimal vendored marshal patch that keeps at most N live deferred verifications and cancels older ones. First check CW main for an equivalent change; stop if the patch exceeds about 60 lines or needs anything beyond marshal.

## Decision
- **No upstream equivalent.** At CW main `945f8921c` (2026-12-14), `gates.rs` only moved under `simplex/marshal` (#4994). No open or closed PR bounds the gates.
- **Patch 7:**
  - `Gates` keeps at most `MAX_GATES` = 16 certification gates.
  - Registering one more, through `insert` or `stage`, drops the lowest round's gate.
  - The patch is 20 lines of code in `marshal/application/gates.rs`, plus tests. The tests make the coding tests' `gates()` accessor take any application.
- **Why cancelling is safe** (pinned CW, `2a4fd93`):
  - **A dropped gate stops its verification at its next wait.** Each wait selects on its sender's `closed()`:
    - coded `deferred_verify` (`marshal/coding/marshaled.rs:399`, `426`, `489`);
    - the coded re-proposal path (`marshaled.rs:937`);
    - standard deferred, through `await_and_validate_parent` and `run_app_verify` (`marshal/standard/validation.rs:144`, `245`).

    What continues: a candidate store or resolver fetch already started completes. A staged proposal's task still waits for its ack. Inline's gate is only the block's durability. So the cap bounds the gate registry and stops deferred verifications' waits, which is O5's growing work.
  - **A round without a gate still certifies.** `certify` finds no gate in `claim` and verifies from the block's embedded context (`marshaled.rs:1126-1133`, `516`). This is the path every gate takes after an unclean restart (`marshaled.rs:630`). Standard deferred does the same (`standard/deferred.rs:851-858`). Inline fetches and persists the block (`standard/inline.rs:631`). A gate whose sender is gone already recovers through `gates::drive` (`gates.rs:323`).
  - **Claimed rounds are never affected.** A certification in progress is not in the map: `claim` removes its gate before driving it (`gates.rs:173`).
  - **A staged proposal's block survives.** Its gate counts toward the cap, and `stage` may drop it on admission. Its staged block and ack stay, so the lock-in broadcast or `claim` still persists it.
  - **The gate never makes a certification succeed;** it only lets one reuse work. Dropping it costs at most one verification again, never safety.
  - **One marshal-level difference** (Codex rounds 1–2): for a non-boundary block re-proposed at a later round, the gate holds a rejection, and the restart path would verify it from its embedded round instead. Certification is asked only for a notarized round. Honest verifiers refuse to notarize such a re-proposal, so with less than one-third Byzantine stake the notarization cannot form, and no finalize vote follows. This is upstream's restart behaviour, unchanged.
- **N = 16, from measurement.** These are observations from the runs below, not a protocol bound: a delayed notarization or an uncertified parent can postpone a claim while later gates arrive, and the cap then costs a re-verification.
  - **Method:** temporary counters in `claim`, not committed, record two numbers. One is the gates of later rounds present when a gate is claimed. If that is ever ≥ N, the cap would have cost a re-verification. The other is the live gates at any claim. All seven members ran in one process.
  - **Scenarios:** `kestrel-sim`'s coded scenarios, ignored ones included. `t9_votes_keep_flowing` is ignored as a known failure and failed as known.

    | Scenario | Later-round gates at a claim (max) | Live gates (max) |
    | --- | ---: | ---: |
    | `coded_smoke`, `coded_recovery` (5), `t9_flooded_slow_leader` | 0 | 2 |
    | `m1_stall_recover` (2-minute stall, a member restarted) | 0 | 2 |
    | `m1_stall_recover_five_minutes` | 0 | 9 |

  - **With the cap in place** (Codex round 1 asked for it): the same nine scenarios count each eviction, and each claim that finds its gate evicted. At 16: no eviction and no miss anywhere. At 4, as a check of the margin: 5 evictions in the 5-minute stall, all of gates never claimed, so no miss.
  - **Reading:** Simplex claimed every gate before verifying a later view, so in these runs any N ≥ 1 never cancels a verification that certification would use. The live count grows only with views verified but not certified (nullified ones), 9 in five minutes of stall.
  - **Why 16:** it is above every count observed. It bounds a stall's backlog to 16 unclaimed gates, whose deferred verifications each hold at most one block, instead of a number growing with the stall. Claimed certifications and staged acknowledgments are outside the registry.
- **Upstream:** the owner filed the O5 issue as commonwarexyz/monorepo#6241 (2026-12-14). The offered PR, this patch adapted to CW main's paths, is in `docs/research/cw-dropped-verification-issue.md`. Kestrel drops Patch 7 when upstream merges an equivalent change.

## Alternatives considered
- **A Kestrel-side bound on the work:** a change signal or polling bounds each walk's work, not the number of walks (6b rounds 1–4).
- **Cancelling only verifications Simplex abandoned:** marshal cannot see that. Coded `verify` hands Simplex the shard-validity receiver, not the gate.
- **Dropping by view distance below the current view:** marshal does not know the current view, and Simplex still certifies notarized views below it (`simplex/actors/voter/actor.rs:1285-1303`).
- **Waiting for upstream:** the backlog stays unbounded until a release carries a fix.

## Consequences
- **Rules:** E1 is added in the consensus spec. 6b deletes the writer's change signal and returns its walk to plain polling, now bounded by 16 live verifications.
- **F6's O5 is closed in Kestrel** by a bound; the upstream issue stays to file.
- **Cost:** a gate cancelled and later certified verifies again, and fetches its block if it is gone. That never happened in the measured runs.
