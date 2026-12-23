# Disk syncs per block and per payment

Date: 2026-12-23. The measurement decision 0060 (D-1) asks for. No node code changed.

## Answer
- **A validator makes 32 durable disk operations a block:** about 0.6 to 0.7 a payment at n = 7 and 0.36 to 0.44 at n = 13, with the drive at its best and 300 transfers a second offered.
- **What a payment mostly waits for is the store's commit:** 11 waits, one after another, before the block is published, and one more before the store is free again. For all of that time the store is locked: the validator takes in no transfer from a client, and cannot build or check a block. Validators then drop some of the transfers waiting to come in, and the load sends those again about 10 s later. That is the likely source of the 11 s p99: it goes when the store's operations are free.
- **Change 1 (below) does most of what can be done at the drive's best:** p99 falls from about 11 s to 1 s at n = 7 and 2 s at n = 13, and p50 from 450 to 496 ms down to about 440, and from 679 to 846 ms down to about 595. Change 2 takes n = 7 to about 397 ms and shortens p99 further; at n = 13 its p50 gain is within the spread. Change 3 showed no gain.
- **n = 13 ends up at its bar of 600 ms, not safely under it:** its runs fall between 567 and 645 ms with any of the three changes.
- **None of the three rescues the slow state.** The chain then commits 80 to 90 of 300 transfers a second today, 99 to 118 with change 1 and 167 to 191 with changes 1 and 2.

## Operations per block, by source
One validator, n = 7, 300 transfers a second. "File" is making a new file: its partition's directory, the storage directory and its header are synced before its first use, and its partition's directory once more when it is deleted.

| Source | Data | Record or small append | File | Total | Does a payment wait for it? |
| --- | ---: | ---: | ---: | ---: | --- |
| Vote journal (one new file a view) | 1 | 3 | 4 | 8 | Yes: before the notarize and finalize votes leave, and before marshal hears of the notarization and the finalization |
| Marshal: block and certificates by view | 6 | 0 | 0 | 6 | Yes: for the block and its notarization (4, two waits at most), then for the finalization (2, at once) |
| Marshal: finalized blocks and finalizations | 4 | 0 | 0 | 4 | Yes: one wait (all 4 at once), before the block reaches the store |
| Marshal: progress | 0 | 1 | 0 | 1 | Not this block's, but it can hold up marshal's next one |
| Store: write-ahead log (one new file a block) | 1 | 0 | 4 | 5 | Yes: 4 waits, and the deletion's before the store is free |
| Store: commit point | 0 | 1 | 0 | 1 | Yes |
| Store: history | 1 | 1 | 0 | 2 | Yes: 2 waits |
| Store: state and its sizes | 2 | 1 | 0 | 3 | Yes: 3 waits |
| Store: receipts | 2 | 0 | 0 | 2 | Yes: 1 wait (both at once) |
| **All** | **17** | **7** | **8** | **32** | |

After the finalize votes, the finalization's vote-journal record, marshal's two archives and the store's commit wait for each other in a row. The first three stay under every option below.

Every kind takes about 3 ms (p50) on this drive at its best and 18 to 23 ms in its slow state. The exception is the storage directory's sync, which is almost free: 2 of the 32.

**Which of them move the payment p50.** The same run at n = 7 with one source's operations made free, two runs each:

| Free | Drive at its best (today 496, 496, 450 ms) | Slow state (today 1,533, 1,519 ms, 81 to 88 a second) |
| --- | ---: | ---: |
| The whole store | 390, 385 ms; p99 0.5 s | 663, 641 ms, 300 a second |
| The whole vote journal | 499, 456 ms; p99 11 s | 1,441, 1,504 ms, 68 to 71 a second |
| All of marshal | 500, 484 ms; p99 11 s | 1,405, 1,701 ms, 62 to 68 a second |

Only the store's row differs from today by more than the spread.

## Options
1. **Make the next WAL file ahead of time, and delete old ones off the lock.** A block then waits for one sync there instead of 4. The block's own sync stays where it is. Three conditions keep it safe:
   - The new file must be fully durable (both directories and its header) before a block is written to it. If it is not ready, the block waits, as today.
   - Restart must accept a file made ahead and never written to, and must still tell it from a damaged entry (storage G4, step 5). A crash test must stop the node at that point.
   - The deletion must finish before the next block is written to the WAL. Restart accepts at most 3 WAL entries and calls more corruption (storage G4), so deletions must never fall behind.

   Kestrel's code only; a storage spec change (G2) and crash tests for a stop during both.
2. **Sync history, state, sizes and receipts at the same time**, after the commit point: two waits instead of 6, since history and sizes each sync their data and then a small record. All still finish before the block is published. A crash can then leave any mix of them at the old or the new block, where G4 today relies on a fixed order, so the restart rules and crash tests must cover every mix. Storage spec change.
3. **Make the next vote-journal file ahead of time, and delete old ones off the voter's loop.** The vote's own sync still finishes before the vote leaves. The same condition as in 1 applies: no vote is written to a file that is not yet fully durable, or a crash could lose a synced vote. Commonware's code: a small patch to our copy, or a change upstream. Consensus spec change.
4. **Publish once the WAL entry and the commit point are synced**, and sync the other stores after. **This delays syncs that crash recovery depends on, and the owner has ruled it out.** It is here only to show what that costs.

Options 1 to 3 weaken no sync if those conditions hold.

## Every run
Each option gives the operations it takes out of the way no time, and all others the drive's recorded times. RAM, the floor: 365 ms at n = 7 and 500 ms at n = 13 (one run each). A p50 covers only transfers that committed as first sent, so where the rate is far below 300 a second, read the rate.

### n = 7, drive at its best (bar 500 ms)

| | Payment p50, each run (ms) | Spread (ms) | Meets the bar | p99, each run (s) | Committed a second |
| --- | ---: | ---: | --- | ---: | ---: |
| Today | 496, 496, 450 | 46 | Yes | 11.2, 11.0, 10.7 | 289 to 292 |
| **1.** WAL files made ahead | 440, 443 | 3 | Yes | 1.0, 0.8 | 300 |
| **1 + 2.** and the stores synced at the same time | 398, 395 | 3 | Yes | 0.6, 0.6 | 300 |
| the same, if syncs at once cost nothing extra | 418, 399 | 19 | Yes | 0.6, 0.6 | 300 |
| **1 + 2 + 3.** and vote-journal files made ahead | 407, 415 | 8 | Yes | 0.6, 0.6 | 300 |
| the same, if syncs at once cost nothing extra | 398, 416 | 18 | Yes | 0.5, 0.6 | 300 |
| **1 + 3 + 4.** publish before the other stores are synced (ruled out) | 402, 400 | 2 | Yes | 0.5, 0.5 | 300 |

### n = 7, drive in its slow state (bar 500 ms)

| | Payment p50, each run (ms) | Spread (ms) | Meets the bar | p99, each run (s) | Committed a second |
| --- | ---: | ---: | --- | ---: | ---: |
| Today | 1,533, 1,519 | 14 | No | 24.8, 22.8 | 81 to 88 |
| **1.** WAL files made ahead | 1,401, 1,449 | 48 | No | 22.5, 18.0 | 99 to 103 |
| **1 + 2.** and the stores synced at the same time | 1,540, 1,416 | 124 | No | 15.8, 15.5 | 167 to 174 |
| the same, if syncs at once cost nothing extra | 1,322, 1,487 | 165 | No | 15.0, 14.7 | 172 to 175 |
| **1 + 2 + 3.** and vote-journal files made ahead | 1,379, 1,571 | 192 | No | 16.1, 15.7 | 150 to 151 |
| the same, if syncs at once cost nothing extra | 1,553, 1,282 | 271 | No | 14.7, 14.0 | 166 to 193 |
| **1 + 3 + 4.** publish before the other stores are synced (ruled out) | 672, 688 | 16 | No | 1.7, 1.6 | 299 to 301 |

### n = 13, drive at its best (bar 600 ms)

| | Payment p50, each run (ms) | Spread (ms) | Meets the bar | p99, each run (s) | Committed a second |
| --- | ---: | ---: | --- | ---: | ---: |
| Today | 679, 846, 765 | 167 | No | 11.4, 10.9, 10.9 | 287 to 294 |
| **1.** WAL files made ahead | 609, 603, 574 | 35 | In 1 of 3 | 1.8, 2.0, 1.7 | 298 to 300 |
| **1 + 2.** and the stores synced at the same time | 619, 584, 567 | 52 | In 2 of 3 | 1.5, 1.3, 1.1 | 299 to 301 |
| the same, if syncs at once cost nothing extra | 582, 609, 621 | 39 | In 1 of 3 | 1.1, 1.4, 1.5 | 301 to 302 |
| **1 + 2 + 3.** and vote-journal files made ahead | 597, 597, 575 | 22 | Yes | 1.3, 1.3, 1.2 | 300 |
| the same, if syncs at once cost nothing extra | 645, 601, 623 | 44 | No | 1.8, 1.3, 1.4 | 299 to 300 |
| **1 + 3 + 4.** publish before the other stores are synced (ruled out) | 499, 516, 525 | 26 | Yes | 0.8, 0.9, 0.9 | 300 to 301 |

### n = 13, drive in its slow state (bar 600 ms)

| | Payment p50, each run (ms) | Spread (ms) | Meets the bar | p99, each run (s) | Committed a second |
| --- | ---: | ---: | --- | ---: | ---: |
| Today | 1,714, 1,919, 1,700 | 219 | No | 30.4, 25.0, 22.5 | 80 to 90 |
| **1.** WAL files made ahead | 1,764, 2,248, 1,938 | 484 | No | 21.1, 21.2, 19.3 | 115 to 118 |
| **1 + 2.** and the stores synced at the same time | 2,390, 2,079, 2,167 | 311 | No | 15.3, 15.7, 15.7 | 186 to 191 |
| the same, if syncs at once cost nothing extra | 2,476, 2,331, 2,287 | 189 | No | 14.1, 13.9, 14.7 | 222 to 240 |
| **1 + 2 + 3.** and vote-journal files made ahead | 2,443, 2,452, 2,248 | 204 | No | 15.3, 15.5, 14.9 | 191 to 202 |
| the same, if syncs at once cost nothing extra | 2,527, 2,340, 2,387 | 187 | No | 12.8, 13.5, 13.2 | 237 to 243 |
| **1 + 3 + 4.** publish before the other stores are synced (ruled out) | 875, 862, 837 | 38 | No | 2.7, 2.6, 2.6 | 299 to 300 |

- **Spread:** the same setup gave p50s up to 52 ms apart with a change at the drive's best, and 167 ms apart today at n = 13. A smaller difference between two rows means nothing.
- **At n = 13 "Yes" is not firm.** The rows that say "nothing extra" have less disk time than the rows above them, and still met the bar less often.
- **Option 4's cost of being ruled out:** nothing at n = 7 at the drive's best, about 80 ms at n = 13, and the whole slow state: it is the only one that keeps up with 300 a second there.

## How much of change 2's gain depends on syncing at once
**All of it.** Change 2 removes no operation; one after another, they would take as long as today. So its gain is what the drive saves by taking them together.

Checked on the real drive, without a node: the same 7 operations with a block's sizes, one after another and at once in turn, 40 s a run. "Emulated" is the longest of independent times.

| Time for the 7 operations, p50 | One after another | At once | Emulated at once | Share of the emulated saving that is real |
| --- | ---: | ---: | ---: | ---: |
| Drive at its best, 3 runs | 21.7, 21.9, 22.1 ms | 10.4, 10.3, 10.6 ms | 6.8, 6.8, 6.9 ms | about 76% |
| Slow state, 1 run | 126.8 ms | 60.6 ms | 44.1 ms | about 80% |

A second run meant for the slow state found the drive partly recovered, and is left out. The "1 + 2" rows above charge about what the real drive took (five at once as two waits in a row, the two records as one). Not checked: other operations of the node reaching the drive at the same moment.

## Recommended
1. **Build change 1 first**, as its own pull request with its crash tests, and measure again. It gives most of the gain in p99, all of the p50 gain that shows at n = 13 and about half of it at n = 7, for the least new risk.
2. **Then decide on change 2 from that measurement.** It helps n = 7, the p99, and the slow state's rate, but needs new restart rules for every mix of stores.
3. **Leave change 3.** It showed no gain and touches consensus code.

The slow state needs something else: fewer operations in total, or a drive without that state.

## How it was measured
- `scripts/measure.py`: real validators on one PC with emulated home links, 300 transfers a second, 45 s windows after 15 s of load. `scripts/measure/syncshim.c` times and names every `fsync`, `fdatasync` and `RWF_DSYNC` write, the ways Commonware's runtime makes data durable on Linux while it runs.
- The drive's times come from a validator on this PC's consumer QLC SSD, two runs of 60 s, split into the drive at its best (p50 3.2 ms) and its slow state (20.4 ms). A validator with its files in RAM waits those times, kind by kind, each from its own starting point.
- **Check against the drive, one validator on it and the other six in RAM,** time from a block's timestamp to its commit at that validator (p50): at the drive's best 273 ms real, 273 and 272 ms emulated; in the slow state 895 ms real, 686 ms emulated (one run each). So the slow-state figures above are too good.
- **#134's published drive figures were wrong:** its tool missed the `RWF_DSYNC` writes, 7 of the 32, gave every kind the same times, and a fifth of its "best" recording was in the slow state.

## How far to trust it
- One PC, one drive, two or three runs a cell.
- Two (n = 13) or three (n = 7) runs shared the PC at once, which was at most 43% busy. Today's 450 ms at n = 7 is a run that had the PC to itself, so the runs side by side may read up to about 45 ms high.
- A transfer sent again is a new transaction with its own send time, so the first 10 s are never counted: the slowest payments are understated.
- An emulated wait does not slow the others down, as a busy drive would.
