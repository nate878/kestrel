# 0033: M1's scope, guardrails and pull-request plan

Date: 2026-12-12
Status: accepted (goal and guardrails); the specs and plan await the owner's approval

## Context
The owner approved M1's goal on 2026-12-12: every component on one PC under Commonware's deterministic simulation, ending with the design's one local-devnet script, which runs real node processes on loopback with test keys only. Guardrails: no batches spec (batch spreading is M6, and launch uses stock Commonware); specs in the lean style, one or two lines per rule plus its proving test; and a network spec that covers only what M1 needs, with S3 still parked.

## Decision
- **Specs:** three new pages.
  - `docs/spec/protocol.md`: transaction, header, block, genesis and limits.
  - `docs/spec/execution.md`: accounts, transfer validity and effects, fees, block validity and production.
  - `docs/spec/network.md`: M1's channels, peer set, transaction admission and the devnet.
  - The signer and consensus specs are implemented as they stand, once the owner approves them. Both are still marked "approval pending".
- **One epoch:** genesis sets L = 2⁶³, as M2 already does (wallet-trust spec). The epoch driver, handoffs past epoch 0 and committee changes are M3's; consensus T7 moves there.
- **Transfers only:** the other launch types keep reserved type numbers (protocol spec).
- **Fees:**
  - **Burned:** a fixed fee per byte, a per-signature fee and a creation fee.
  - **Tips:** they go to the proposer's payout account, named in genesis, which M3 replaces with validator registration.
  - **Receipts:** one tip receipt per block keeps every balance change in a receipt (wallet-trust H5).
- **Submission:** M1's client sends each transaction to every validator. There is no gossip, and M2's public nodes forward to the next two leaders.
- **Transport:** the devnet's real processes need the hybrid handshake, which is S3's. Network spec O-N1 asks the owner to choose; the recommendation is to wait for S3, with the devnet script built last.

### Pull requests, in order

Each pull request is one concern of about 400 lines of logic, and builds and passes on its own.

1. **Protocol crate:** encodings, vectors and fuzz targets. It also moves the HeaderV1 reader, the receipt leaf and scheme 1 into `kestrel-protocol` (STATUS item 8).
2. **Ledger:** account records, V, E and F, receipts, and genesis state from the genesis body. `Store::certify` executes real blocks, and the WAL entry and records follow the execution spec, which changes the configuration ID.
3. **Recent-block index and block building:** V2's index, rebuilt from the retained archive at restart, and BP1–BP2.
4. **Transaction pool and admission:** network T2–T4.
5. **Signer crate:** the signer record, K0 for epoch 0 from genesis, K1, K3, K5 and K6's retirement. Rotation stays in M3.
6. **Node assembly under the deterministic runtime:** the application (propose, verify, certify), marshal's delivery into `Store::deliver` and catch-up (STATUS item 7), and the engine with the signer. Sim scenarios: `m1_transfers_finalize`, `m1_catch_up`, and a kill and whole-committee restart.
7. **Network wiring:** channels and the message limit (C1, C2), the peer set (PS), the transaction channel, and the proof channel with `certified` from marshal (STATUS item 6). Sim scenarios: `m1_flooded_peer`, `m1_client_cannot_vote`.
8. **CLI and devnet:** `kestrel devnet init`, `kestrel node start`, the load client and `scripts/devnet.sh` (D1–D3), gated on O-N1.
9. **Characterization:** the devnet at n = 7 and 13, measuring CPU, memory, finality and upload (STATUS item 9), after pull request 8.

The rest of S5 runs once the devnet runs (decision 0028).

## Alternatives considered
- A batches spec in M1: batch spreading is M6, and launch uses stock Commonware (owner).
- All launch transaction types in M1: staking and validator types belong to M3, and key changes are not needed before M2's `send`.
- Mempool gossip: the design has none. Leader forwarding bounds the traffic.
- A devnet on Commonware's classical link: it breaks two hard rules (network spec O-N1 (b)).

## Consequences
M1 runs the whole validator in the simulation with real transactions, fees and receipts, so M2 adds only the faucet, the wallet commands and a public node. The devnet script, and the real-hardware characterization that follows it, wait on O-N1. If the owner chooses (a), they also wait on Commonware's release. Revisit O-N1 if that release has not come when pull request 7 merges.
