# 0041: the node's assembly (M1 PR 6)

Date: 2026-12-14
Status: accepted (owner, 2026-12-14, with the M1 PR 6 plan, #84)

## Context
M1 PR 6 assembles the validator in `kestrel-node` and makes the simulation run it (decision 0033; carried requirements 1–12, `docs/superpowers/plans/2026-12-13-m1-pr6-node.md`). Six points needed a decision before code. The first is requirement 10: CW's batcher can drop a `Constructed` own vote on overflow before the reporter sees it (`simplex/actors/batcher/ingress.rs:133-150`). K3 would then leave BINDING older for longer than AR4's one write. The owner directed that own votes come from a path that cannot drop them, without widening AR4's window.

## Decision
- **D-1: K3 listens to the vote channel's sender.**
  - **What it hooks:** the voter syncs its journal before it releases an own vote: `notify` asserts it (`simplex/actors/voter/actor.rs:1017-1068`). `publish_vote` then hands the vote to the batcher and to the vote channel's sender (`actor.rs:379-399`). Only the voter holds that sender, and it sends only its own votes (`simplex/engine.rs:228-246`).
  - **Why it cannot drop:** `WrappedSender::send` calls the inner `Sender::send` synchronously (`commonware-p2p utils/codec.rs:52-72`). `Sender::send` is a provided trait method whose default body applies the rate limits (`commonware-p2p lib.rs:173-214`). `OwnVotes<S>` overrides it: it raises a latest-epoch cell from the vote's subject, then forwards to the inner sender's `send`.
  - **The wrapper is transparent** (owner, 2026-12-14): it passes the same recipients, bytes and priority, returns what the inner sender returns, and its `check` is the inner sender's. A test proves it.
  - **At restart:** the voter reports replayed own votes straight to the reporter (`actor.rs:1173-1201`). `Reporter::report` is synchronous (`consensus/src/lib.rs:399-410`), so the node's reporter raises the same cell.
  - **The write:** the record's task waits on the cell and calls `record_vote`. The cell keeps only the highest epoch, so it neither overflows nor loses the epoch K3 needs. Raising it never blocks voting.
  - **AR4 is unchanged:** one write after the first durable vote of an epoch.
- **D-2: the sim's execution-time charge is a `test-utils` hook on the store task** (owner, 2026-12-13: sim-only). The store counts the blocks its ledger executes (`Store::executions`, under `test-utils`), and the writer calls `Charge` with each successful request's count when it is positive. CI's `release_has_no_test_utils` keeps it out of release builds.
- **D-3: CW's block traits are implemented in `kestrel-node`** (`node::block::Block`). Protocol P6 keeps CW's runtime out of `kestrel-protocol`, and `commonware-consensus` would bring it in.
- **D-4: the descriptor limit (F4).**
  - At start, `node::limits::raise_nofile` raises the soft `RLIMIT_NOFILE` to the hard limit, and refuses to start when the hard limit is below `NOFILE_MIN` = 4,096.
  - **The code:** `libc::getrlimit` and `setrlimit` (`libc` is already in the lockfile), one `unsafe` block each, as CW's runtime calls `getrlimit` (`commonware-runtime utils/thread.rs:75-79`).
  - **macOS** (owner, 2026-12-14): the soft limit is never set to `RLIM_INFINITY`, which `setrlimit` refuses there. It is capped at `OPEN_MAX`, the platform maximum.
  - **Why 4,096:** at full retention the node needs well under 1,024 files: about 136 archive files, 140 history files and 80 state-log files at 10⁶ accounts (STATUS F4), plus marshal's archives and caches, the voter's journal sections, and up to 2 × 23 sockets.
  - The binary calls it first (PR 9).
- **D-5: the measurement scenarios run real transfers.** The sim's `load` generator signs transfers from genesis-funded accounts at the old rates. It sends each new account's payments one at a time until its keys are committed (decision 0039, D-1), and submits them to each node's admission directly until PR 7's transaction channel.
- **D-6: `s4_sync_from_empty` (T13) is kept.** Its serving members are real nodes; only its syncing member stays sim-driven, until PR 8's `m1_state_sync`.

## Alternatives considered
- K3 from the batcher's reports, with AR4's window widened: rejected by the owner.
- A Commonware patch to report own votes from the voter: not needed, since CW's `Sender` trait allows the wrapper.
- Charging execution time outside the node: it cannot see store work.
- The `rlimit` crate: a new dependency for two calls.

## Consequences
Rules: K3's source changes (one rule replaced). Network D2 gains the descriptor check (one rule added; STATUS F4's backup measure). Nothing in Commonware is patched.
