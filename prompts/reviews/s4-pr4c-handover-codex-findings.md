# Codex findings: S4 PR 4c, the sync handover

## Round 1

Reviewer: Codex CLI, read-only, on `s4/sync-activate` at the prompt commit after `c94ca1a`. Prompt: `s4-pr4c-handover-codex.md`. The review, verbatim:

> **Verdict: Request changes.** `git diff --check` passed. Review was static in the read-only sandbox.
>
> | Severity | File or rule | Issue | Evidence | Smallest fix |
> |---|---|---|---|---|
> | High | `handover.rs:137–147, 213–221` | `finish` can publish an ID for a directory whose state was never synced. | It accepts an independent `Layout` and `State`, then checks only the state root. State synced under another prefix can pass, leaving the destination stamped before G4 fails. `begin` then refuses retries. | Bind state sync and handover to one destination and validate that binding before writes. |
> | Medium | `handover.rs:181–196`, `disk.rs:147–175, 250–252` | Empty WAL sections can survive retries and accumulate across targets. | CW durably creates the section before writing the frame. After a crash, an empty section yields no frame, so `Wal::is_empty` skips cleanup. Recovery opens every section, and the replay cap counts only selected frames. | Remove the no-ID WAL partition before opening a fresh WAL. |
> | Medium | `handover.rs:86, 152–168` | The retention span has no enforced bound. | `finish` loads `X.height - b` digests before validating pin count. CW rebuilds the archive index from every retained record on open. The reuse predicate itself uses an indexed gap lookup. | Enforce the supported retention span at `begin`, check pins before archive reads, and feed history in bounded chunks. |
> | Low | `handover_tests.rs:25–26, 161–167` | The test skips the commit that should prune X’s WAL section. | The fixture ends at X+2, but the assertion needs X+3’s header and breaks before committing X+2. | Extend the fixture and assert that X’s WAL section is gone. |
>
> At `2a4fd93`, CW syncs the operation journal and persists the frontier and grafted metadata before returning. The extra state sync is redundant. G4 guards both re-application and replay, and G5 acknowledges X by digest. Refused backfill writes nothing. Wrong-count pins leave history untouched, while wrong-root pins write and discard scratch history as specified by Y2. Neither installs peer data.
>
> **Missing tests**
>
> - Fault-inject inside floor/archive reset, cross-section backfill sync, history reset/append, WAL replacement, and boundary/ID writes.
> - Retry across a changed target and floor after an interrupted replacement.
> - Reject matching-root state from a different destination before publishing the ID.
> - Redeliver X through G5, then commit through X+2 and reopen.
> - Restart after refusing a response with a valid prefix and invalid tail, then verify no prefix was persisted.

### Responses

All findings were checked against the code and fixed test-first. Spec `4b8c9d1`, red `8d89b51`.

- **High, `finish` can stamp a directory whose state is elsewhere: confirmed, fixed.**
  - **Reproduced:** with a state synced under another prefix at X's root, `finish` wrote the ID, then G4 halted with "synced boundary entry is never re-applied". `begin` then refused every retry, so the directory had to be wiped.
  - **Fix:** `State` now keeps the prefix it was opened or synced under. Before anything is written, `finish` refuses a layout whose prefix is not the handover's, and a state whose prefix is not the handover's (`Error::Handover`).
  - **Test:** `handover_refuses_a_state_from_elsewhere` covers both cases. Each leaves the directory unopenable, and an honest handover then completes.
  - **Why not have the handover run the state sync itself:** that would put the state sync's peer and retry handling, and the generic parameters, into `Handover`. Checking the prefix closes the same hole with less code.
- **Medium, empty WAL sections survive: confirmed, fixed.**
  - **Reproduced:** an empty section blob at X + 5 survived the handover.
  - **Fix:** `finish` now always destroys the WAL partition before appending X's entry, whether or not it holds a frame.
  - **Test:** `handover_replaces_the_whole_wal`. The WAL then holds only X's section.
- **Medium, no bound on the retention span: fixed by streaming, without a new limit.**
  - RT1's window is 7 days plus 1 hour, about 2.4 million heights at 250 ms, and no constant in blocks exists. A cap would be a new Limits row needing the owner, so the work is bounded instead.
  - `History::sync_from` checks the pins' count before the archive is read.
  - The digests are streamed from the archive in chunks of at most `APPEND_CHUNK` (4,096) through `HistorySync::append`, so memory no longer grows with X.height − b.
  - `History::sync` itself now runs on the same streamed path.
  - **Test:** `history_sync_in_chunks_takes_exactly_the_suffix`. Appending past the suffix is the node's `SyncDigests`, never a wrong root blamed on the peer.
  - CW's archive index over the held run is the same one every node keeps for its window.
- **Low, the fixture never commits X + 2: confirmed, fixed.**
  - The chain now reaches X + 3, so `assert_handed_over` commits X + 1 and X + 2 and reopens after each.
  - It then asserts that X's synced WAL section was pruned: the oldest section is X + 1.
- **Missing tests:**
  - **Faults inside steps:** `handover_torn_writes_restart` makes every sync fail, keeping a random prefix of unsynced writes, at seven points:
    1. while resetting an earlier attempt's archive and floor;
    2. inside the second backfill response, which crosses an archive section;
    3. inside the history sync;
    4. inside the leaf append;
    5. inside the WAL replacement;
    6. inside the boundary record;
    7. inside the ID write.
    Each failure is a storage error, never corruption. Each restart refuses to open, then completes the handover. These passed on the first run.
  - **Retry across a changed target and floor after an interrupted replacement:** covered by `handover_restarts_with_another_x` (X + 1 stopped after its WAL entry, then X; a lower b; a hole) and by the torn `Begin` case.
  - **A state from a different destination:** `handover_refuses_a_state_from_elsewhere`.
  - **X redelivered through G5, then commits through X + 2:** in `assert_handed_over`.
  - **A response with a valid prefix and a bad tail:** in `handover_drops_bad_peers_and_goes_on`. It is refused whole, and a handover begun again still wants X.
- **Durability:** Codex confirmed that CW syncs the operation journal and its metadata before returning, so no explicit sync was added.
