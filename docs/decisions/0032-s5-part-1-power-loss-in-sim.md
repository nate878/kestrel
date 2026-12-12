# 0032: S5 part 1 runs power loss in the simulation

Date: 2026-12-12
Status: accepted

## Context
Decision 0028 runs S5's flush-latency and power-loss checks before M1. The signer spec places T1 and T4 in `sim/`, under Commonware's deterministic runtime with storage fault injection. Before M1 only two kinds of flush point exist: the vote journal's sync and the simulation's block store. The signer record and the handoff record come with the signer in M1.

## Decision
- **Power loss:** Commonware's deterministic runtime ends a run and keeps its storage as a power cut would. An unsynced write is lost, kept as a prefix, or kept as a random subset of its bytes (CW `FaultConfig`, `PartialWriteMode`). A second run restarts from that storage.
- **Whole committee:** that crash takes every node's storage at once, so each power loss is a whole-committee loss. P1 halts one member at a flush point first, so the loss lands exactly there.
- **Across the loss:** the run's ledger of released votes is kept across the two runs, so a vote released before the loss and one after it are compared.
- **What waits for M1:** T1's rows for the signer record (K3, K5, K6) and the handoff (K0) run when that code exists.
- **Flush latency:** A2's check is measured on the development host only. The 30 ms constant stays until hosts under WSL2 and the friends' machines are measured with the rest of S5.

## Alternatives considered
- Power loss of one node while the others run: CW's deterministic runtime cuts storage for the whole run only. Killing one node keeps its unsynced writes, which is T6's kill -9 case.
- Real power cuts on hardware now: these need the friends' machines and a running node. They are the rest of S5, after M1 (decision 0028).

## Consequences
The local recovery after a torn journal or block write is tested at every existing flush point, with the whole committee down at once, which is T4's case. A single node losing power while its peers run is covered only by its parts: its own torn storage (P1) and peers that continue (T6). The friends' hardware, lying drives and WSL2 remain open until the rest of S5.
