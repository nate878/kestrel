You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 3 (the last of the budget) (network input bounds, a hard rule: up to 3 rounds). M1 PR 7a, plan `docs/superpowers/plans/2026-12-15-m1-pr7-client-channels.md` Tasks 1–4; decision `docs/decisions/0052-m1-pr7-client-channels.md` (D-1 to D-3 approved by the owner; D-4 is new in this PR).

**What it does:**
- `crates/node/src/clients.rs` (new): the ingress network's two channels. A transaction task (`Admission::receive` per frame, store read lock then admission lock), a verifier task (`verify_next`, sleeping 1 ms while work waits on the budget, 10 ms when the queue is empty), the proof builders (`Service::run`), and a proof task: immediate answers sent at once; queued answers turned into frames by `reply_frame` with marshal's finalization; at most `WAITING` (67) answers awaited, each with its frame's assembly (marshal's lookup included); replies go through CW's `send` (D-4 withdrawn).
- `crates/node/src/proofs/frames.rs`: `reply_frame` is async; `certified` returns `Option`, `None` answers `busy` (storage Y6); a finalization that does not name the anchor (`finalized_block`) is refused like a failed self-check (P5).
- `crates/node/src/engine.rs`: takes `Clients` from the ingress network and runs `clients::serve` with marshal's `get_finalization` once marshal's mailbox exists; its `Stop` ends the engine.
- `crates/node/src/channels.rs`: the two networks' channel sets, peers (19 and 4) and C2's bound per network.
- `crates/execution/src/ledger/order.rs`: BP2 sorts a sender's queue by (nonce, `Priority`) (D-2).
- `sim/`: members register the two client channels on the run's single network (7b adds the ingress network and the client); the sim's own verify task is deleted.
- Specs: `docs/spec/network.md` (Definitions, C2, PS1, T1), `docs/spec/storage.md` (P2, P5, Y6), `docs/spec/execution.md` (BP2).

**Review** `git diff origin/docs/m1-pr7-plan...HEAD`. Round 2 (`prompts/reviews/m1-pr7a-codex-findings.md`) found a High in D-4's held replies; D-4 is deleted (replies go through CW's `send`, which drops a recipient over its rate), and a reply's frame is now assembled inside the bounded set of awaited answers. Check the deletion left no stale path, and the bound and stop behaviour of the new `answer` loop; then anything earlier rounds missed.

## Check

1. **Bounds on network input (hard rule).** Can any client input grow a Kestrel queue, task count or allocation without bound? `answer`'s `FuturesUnordered` (`WAITING`), its interaction with `Ingress`'s queue (`proofs::QUEUE`, CW `mpsc` capacity semantics), and the reply pacing: can a client hold the proof task (and so every other client's answers) for long by its request pattern? Is `sleep_until` on `check`'s `Err(at)` always progressing (a disconnected peer, a blocked peer)?
2. **Deadlocks and lock order.** The transaction and verifier tasks take the store's read lock (`StoreTask::shared`, tokio-style FIFO `AsyncRwLock`), then admission's; delivery (`app.rs` `deliver`) and `propose` take them as they do. Any path holding admission while awaiting the store lock, or holding the read lock across a store write?
3. **Y6 and P5.** Is marshal's `get_finalization(height)` the right source for the published tip's finalization (CW `marshal/core/mailbox.rs`), and is `finalized_block(..) == header.digest` the right check (wallet-trust E2's payload rule)? Can a valid tip ever disable proof serving through this check?
4. **Stops.** Does every store error or builder `Halt` stop the node, and does nothing answer from an empty store slot? Does aborting the engine stop every client task?
5. **D-2.** Does the new sort key keep `Order` deterministic and BP2's "nonces consecutive" property, and is block validity really unchanged?
6. **Tests.** Does each new test prove what its doc comment and spec line claim (`answers_in_flight_bounded`, `busy_without_finalization`, `bundle_finalization_names_the_anchor`, `engine_serves_clients`, `transaction_frame_reaches_the_pool`, `client_tasks_stop_on_store_failure`, `same_nonce_highest_tip_first`)? Could one pass with its rule broken?
7. A last pass for a High or a behaviour-changing Medium, including the spec text and decision 0052.

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0051, and 0052's D-1 to D-3) unless they break a hard rule.

## Output

Keep it under about 450 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
