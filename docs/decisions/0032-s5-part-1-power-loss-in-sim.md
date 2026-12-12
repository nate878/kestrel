# 0032: S5 part 1 runs power loss in the simulation

Date: 2026-12-12
Status: accepted

## Context
Decision 0028 runs S5's flush-latency and power-loss checks before M1. The signer spec places T1 and T4 in `sim/`, under Commonware's deterministic runtime with storage fault injection. Before M1 only two kinds of flush point exist: the vote journal's sync and the simulation's block store. The signer record and the handoff record come with the signer in M1.

## Decision
- **One member (P1):** the member halts at the flush point and is killed. In the simulation a kill already drops its unsynced writes, because CW's in-memory storage gives each open only the synced contents. Its two partitions, the voter journal and the block store, are then rewritten to the synced contents plus the write in flight, lost or torn: a proper prefix keeps the write's first half, and a subset keeps its even bytes. Each is checked byte for byte before the member restarts.
- **The journal's write in flight:** found from an identical run halted just after the sync. The two runs must halt at the same simulated instant. The voter journal's write buffer is 64 bytes, under a page, so each vote reaches storage before its sync.
- **Whole committee (P2):** Commonware's deterministic runtime ends a run and keeps its storage as a power cut would. Each unsynced write is lost, or kept as a random prefix or subset (CW `FaultConfig`, `PartialWriteMode`). A second run restarts from that storage.
- **Across the loss:** the ledger of released votes spans the loss, so a vote released before it and one after are compared. Each member's synced blocks are reset to the whole blocks its storage holds, so B3 judges later finalizes against what survived.
- **Time to vote again:** each member's time from its start to its first vote in a new view. A journaled vote sent again does not count.
- **What waits for M1:** T1's rows for the signer record (K3, K5, K6) and the handoff (K0) run when that code exists.
- **Flush latency:** A2's check is measured on the development host only. The 30 ms constant stays until hosts under WSL2 and the friends' machines are measured with the rest of S5.

## Alternatives considered
- A whole-committee crash at each flush point, with CW's random tears (the first draft): it showed neither that the write in flight was torn nor which block was, and it left one member's loss among running peers untested (Codex review).
- Real power cuts on hardware now: these need the friends' machines and a running node. They are the rest of S5, after M1 (decision 0028).

## Consequences
Recovery from a torn journal or block write is tested at every existing flush point, by one member rejoining peers that ran on, and the whole committee's loss is tested at random moments. The friends' hardware, lying drives and WSL2 remain open until the rest of S5.
