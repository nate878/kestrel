# 0060: after the real-process run: disk writes, first-time senders, slow syncs

Date: 2026-12-23
Status: accepted (owner, 2026-12-23, on #134's three questions)

## Context
#134 measured real validators on emulated home links. It left three questions:
- On this PC's consumer QLC drive the payment p50 misses the bar (decision 0058) even with the drive at its best: 823 ms against 500 at n = 7, 967 against 600 at n = 13. In the drive's slow state it is 1.8 and 3.3 s.
- With half the transfers first sends, finality at n = 13 is about 0.8 s to 1 s or more. No bar covers it.
- A validator that lost its stores may not sync within `SYNC_LIMIT`, 30 minutes a start (decision 0053, D-10).

## Decision
- **D-1: reduce disk writes first. No faster-drive requirement for now.**
  - It starts with a measurement and no node code: syncs per block and per payment by source (vote journal, marshal's archives, WAL, state), which of them a payment waits on, and options with the payment p50 each would give on this drive, at its best and in its slow state.
  - **Never weakened or delayed:** the vote journal's sync before a vote leaves the process, and any other sync that safety or crash recovery depends on.
- **D-2: no bar for first-time senders yet.** The simulation's first-send load is fixed first, in its own PR, and `t10_t11_extra_n13_long_first_sends` is run again. A bar is then proposed from those figures.
- **D-3: several 30-minute starts are acceptable for a sync in M2.** The operator guide says so, with the estimates and that each restart resumes. It must be improved before the public testnet (ROADMAP step 6).

## Alternatives considered
- Require a faster drive in M2: friends run validators on ordinary home PCs.
- Set a first-send bar from #134's runs: the simulation that would enforce it does not measure that load today.
- Raise `SYNC_LIMIT`: the limit is what stops a sync that makes no progress (decision 0053, D-10), and a restart loses nothing.

## Consequences
- Until the disk writes are reduced, a validator on a drive like this one misses decision 0058's bar. The bar stays.
- The estimates in D-3 come from two short syncs, not from a long one.
- `kestrel node start` has no syncing start yet, so D-3 applies once M2 builds one.
