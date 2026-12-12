# 0032: S5 part 1 runs power loss in the simulation

Date: 2026-12-12
Status: accepted

## Context
Decision 0028 runs S5's flush-latency and power-loss checks before M1. The signer spec places T1 and T4 in `sim/`, under Commonware's deterministic runtime with storage fault injection. Before M1 only two kinds of flush point exist: the vote journal's sync and the simulation's block store. The signer record and the handoff record come with the signer in M1.

## Decision
- **One member (P1):** the member halts at the flush point and is killed within 1 ms. At the journal's points its voter is parked, so its journal cannot change in that time. In the simulation a kill already drops its unsynced writes, because CW's in-memory storage gives each open only the synced contents. Its two partitions, the voter journal and the block store, are then rewritten to the synced contents plus the write in flight, lost or torn: a proper prefix keeps the write's first half, and a subset keeps its even bytes. Each is checked byte for byte before the member restarts.
- **The journal's write in flight:** the net difference between the durable image and the completed-sync image, including what the sync itself flushes. A drive may keep those bytes in any order. It is found from an identical run halted just after the sync. The two runs must stand at the same millisecond, with every member's latest vote and finalization and every other partition's synced bytes equal, and the sync must change exactly one section. CW's journal replay, with the voter's configuration, must return the same entries from the torn image as from the durable one, and a strict extension of that replay from the completed-sync image. It must hold every vote the member sent, by view, kind and proposal, with no lower bound: a section pruned with a sent vote in it would fail the test, and these fixtures halt before that. The voter journal's write buffer is 64 bytes, under a page, so each vote reaches storage before its sync.
- **The block store's tear:** the simulation's block store has no reader. A torn block checks a rejoin with the damaged block present, and B3 then requires a fresh sync before that member finalizes it.
- **Whole committee (P2):** Commonware's deterministic runtime ends a run and keeps its storage as a power cut would. Each unsynced write is lost, or kept as a random prefix or subset (CW `FaultConfig`, `PartialWriteMode`). A second run restarts from that storage. Whether any write is in flight depends on the random moment, so tears are guaranteed only in P1.
- **Across the loss:** the ledger of released votes spans the loss, so a vote released before it and one after are compared. Each member's synced blocks are reset to the whole blocks its storage holds, so B3 judges later finalizes against what survived.
- **Time to vote again:** each member's time from the start of its start to its first vote in a view past its latest sent or journaled one. The time is taken at the vote tap. Starting a member includes about 10 ms of simulated network registration.
- **What waits for M1:** T1's rows for the signer record (K3, K5, K6) and the handoff (K0) run when that code exists.
- **Flush latency:** A2's check is measured on the development host only. The 30 ms constant stays until hosts under WSL2 and the friends' machines are measured with the rest of S5.

## Alternatives considered
- A whole-committee crash at each flush point, with CW's random tears (the first draft): it showed neither that the write in flight was torn nor which block was, and it left one member's loss among running peers untested (Codex review).
- Capturing each physical write at the barrier and applying CW's per-write retention (Codex round 2): it needs a storage hook inside the voter, which is a new mechanism. A prefix and a subset of everything unsynced are both real power-cut outcomes, and P2 runs CW's per-write retention.
- Real power cuts on hardware now: these need the friends' machines and a running node. They are the rest of S5, after M1 (decision 0028).

## Consequences
Recovery from a torn journal is tested before the journal's sync, by one member rejoining peers that ran on; after the sync, the test checks that the completed sync survives. At the block store's points the member rejoins with no block before its write, with the block absent or torn after its write, and with the whole block after its sync; the mock store has no read path. The whole committee's loss is tested at random moments. The friends' hardware, lying drives and WSL2 remain open until the rest of S5.
