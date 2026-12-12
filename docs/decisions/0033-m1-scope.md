# 0033: M1's scope, guardrails and pull-request plan

Date: 2026-12-12
Status: accepted (owner, 2026-12-12: the goal and guardrails, then the decisions on PR #50 below)

## Context
The owner approved M1's goal on 2026-12-12: every component on one PC under Commonware's deterministic simulation, ending with the design's one local-devnet script, which runs real node processes on loopback with test keys only. Guardrails: no batches spec (batch spreading is M6, and launch uses stock Commonware); specs in the lean style, one or two lines per rule plus its proving test; and a network spec that covers only what M1 needs, with S3 still parked.

## Decision
- **Specs:** three new pages.
  - `docs/spec/protocol.md`: transaction, header, block, genesis and limits.
  - `docs/spec/execution.md`: accounts, transfer validity and effects, fees, block validity and production.
  - `docs/spec/network.md`: M1's channels, peer set, transaction admission and the devnet.
  - The signer and consensus specs are implemented as they stand; the owner approved both on 2026-12-12.
- **One epoch:** genesis sets L = 2⁶³, as M2 already does (wallet-trust spec). The epoch driver, handoffs past epoch 0 and committee changes are M3's; consensus T7 moves there.
- **Transfers only:** the other launch types keep reserved type numbers (protocol spec).
- **Fees:**
  - **Burned:** a fixed fee per byte, a per-signature fee and a creation fee.
  - **Tips:** they go to the proposer's payout account, named in genesis, which M3 replaces with validator registration.
  - **Receipts:** one tip receipt per block keeps every balance change in a receipt (wallet-trust H5).
- **Submission:** M1's client sends each transaction to every validator. There is no gossip, and M2's public nodes forward to the next two leaders.
- **Embedded context:** each block carries Commonware's consensus context, bound into its digest, because coded certification verifies a block it never saw proposed against that context (protocol spec, Block). The leader, and so the tip payout, come from it.
- **Block spacing:** a block's timestamp is at least 50 ms after its parent's (execution BV1), which bounds the recent-block window to 12,000 blocks. It caps an idle chain at 20 blocks a second, against the design's 250 ms target under load.
- **Clock pause:** the design's "a voter whose clock jumps stops voting" is narrowed to the votes the clock informs (execution AP4). Coded notarize votes attest shards and continue, since stopping them would need a Commonware patch.
- **Retention:** M1's nodes keep the last 72,000 heights, which is at least one hour under BV1's 50 ms spacing (wallet-trust RT0) and covers V2's window. A syncing node's bootstrap floor at X is max(0, X.height − 12,000), which covers V2's window, so it never asks for a header below a serving peer's floor while X is within 60,000 heights of that peer's tip. Its retention grows to 72,000 heights as it runs.
- **Queued input:** every channel has burst 1, so Commonware's queues hold at most 320 MiB of frames at M1's largest devnet (network C2). This needs no second network and no change to Commonware.
- **Transport (O-N1, owner):** the devnet's real processes use S3's hybrid handshake. The devnet script waits for the Commonware release with #6030 and #6031, and there are no exceptions to the hard rules.

### Owner decisions on PR #50 (2026-12-12)
- **Unfinalized blocks:** they live in marshal's cache, as Commonware and alto do, with no new mechanism (decision 0034). This removes execution O-E3.
- **O-N1:** option (a), as above.
- **The clock pause:** narrowed to clock-dependent votes (execution AP4), approved.
- **Fees:** the execution spec's values are approved as testnet placeholders, revisited in M3.
- **Account deletion (O-E2) and key changes (O-P1):** decided in M3, not before.
- **The signer and consensus specs:** approved. Signer risk O1 stays open.

### Pull requests, in order

Each pull request is one concern of about 400 lines of logic, and builds and passes on its own.

0. **Patch 6** (consensus D1, decision 0034): vendored with its test, and `kestrel-sim` run for any liveness change.
1. **Protocol crate:** encodings with the embedded context, vectors and fuzz targets. It also moves the HeaderV1 reader, the receipt leaf and scheme 1 into `kestrel-protocol` (STATUS item 8).
2. **Ledger:** account records, V1–V6 and E and F, receipts, and genesis state from the genesis body. V2 walks the block's ancestry directly. `Store::certify` executes real blocks and writes nothing durable (decision 0034). The kind-0 WAL entry, written at commit, and the records follow the execution spec, which changes the configuration ID.
3. **Recent-block index and block building:** V2's index of the last hour, rebuilt at restart from the retained archive and marshal's ancestry, and BP1–BP2, building from a slice of transactions.
4. **Transaction pool and admission:** network T2–T5, feeding pull request 3's builder.
5. **Signer crate:** the signer record, K0 for epoch 0 from genesis, K1, K2, K3, K5 and K6's retirement. Rotation stays in M3.
6. **Node assembly under the deterministic runtime:** the application (AP1–AP6), marshal's delivery into `Store::deliver` and catch-up by marshal's backfill (STATUS item 7), and the engine with the signer. The consensus channels and their limits (C1, C2, PS1) are in place from the start. Before it serves or votes, the node runs G4's recovery and checks its genesis (D2). It then starts Simplex by AP6 and runs G5's delivery, keeping RT0's hour. Sim scenarios: `m1_transfers_finalize`, `m1_catch_up`, `m1_finalize_after_execution`, `m1_committee_clock_jump`, and a kill and whole-committee restart.
7. **Client channels:** the transaction channel and the proof channel with `certified` from marshal (STATUS item 6a). Sim scenarios: `m1_flooded_peer`, `m1_client_cannot_vote`.
8. **State sync:** sync serving's frames, queue and deadline (storage Y6, network C3), with Y1's batches split to fit C1's 1 MiB reply; target and peer selection; and the syncing node's handover, after which X's finalization starts marshal and Simplex (execution AP6). Sim scenario: `m1_state_sync`, including a sync at the exact pruned floor, a maximum-size reply, and a kind-1 finalization naming another header, which halts (decision 0034's residuals). PR 7's flood scenario covers the channels that exist then, and PR 8 adds sync's.
9. **CLI and devnet:** `kestrel devnet init`, `kestrel node start`, the load client and `scripts/devnet.sh` (D1–D4), after S3's handshake lands.
10. **Characterization:** STATUS item 9, whose workload definition is the only one.

The rest of S5 runs once the devnet runs (decision 0028).

## Commonware references for the M1 specs
Pinned v2026.11.0 (`2a4fd93`), vendored line numbers. The specs state Kestrel's rules; these are the Commonware facts they rest on.
- Protocol: BMT root, `storage/src/bmt/mod.rs:1-15`, `104-121`; `simplex::Context`, `consensus/src/simplex/types.rs:22-45`; coded certification reads the embedded context, `marshal/coding/marshaled.rs:516-602`; the digest must bind the context, `consensus/src/lib.rs:96-104`.
- Execution: `verify`'s false is for permanent invalidity, `consensus/src/lib.rs:186-206`; the rest is in decision 0034.
- Network: the resolver's certificate message, `simplex/limits.rs:14-20`; marshal's backfill message, `marshal/limits.rs`; rate limits wait rather than drop, `p2p/src/authenticated/connection.rs:220-235`; per-peer channel queues, `p2p/src/authenticated/channels.rs:207-236`; the simulated network's unbounded queue, `p2p/src/simulated/network.rs:1414-1443`.

## Alternatives considered
- A batches spec in M1: batch spreading is M6, and launch uses stock Commonware (owner).
- All launch transaction types in M1: staking and validator types belong to M3, and key changes are not needed before M2's `send`.
- Mempool gossip: the design has none. Leader forwarding bounds the traffic.
- A devnet on Commonware's classical link: it breaks two hard rules (network spec O-N1).

## Consequences
M1 runs the whole validator in the simulation with real transactions, fees and receipts, so M2 adds only the faucet, the wallet commands and a public node. The devnet script, and the real-hardware characterization that follows it, wait for Commonware's release with #6030 and #6031. If that release has not come when pull request 8 merges, report it to the owner.
