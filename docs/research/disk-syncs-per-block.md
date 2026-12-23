# Disk syncs per block and per payment

Date: 2026-12-23. The measurement decision 0060 (D-1) asks for. No node code changed.

## Answer
- **A validator makes 32 durable disk operations a block, loaded or idle:** about 0.5 to 0.6 a payment at n = 7 and 0.35 to 0.4 at n = 13, at 300 transfers a second.
- **What a payment mostly waits for is the store's commit:** 11 waits, one after another, before the block is published, and one more before the store is free again. For all of that time the store is locked: the validator takes in no transfer from a client, and cannot build or check a block. Validators then drop some of the transfers waiting to come in, and the load sends those again about 10 s later. That is the likely source of the slowest payments: they disappear when the store's operations are free.
- **Three changes that weaken no sync** (options 1 to 3 below) bring the payment p50 on this PC's drive from about 525 to 396 ms at n = 7 and from about 890 to 558 ms at n = 13, both inside the bar. In the drive's slow state they give about 700 and 955 ms, still over it, but the chain then keeps up with 300 transfers a second, where today it manages 125 to 183.

## Operations per block, by source
One validator, n = 7, 300 transfers a second. "File" is making a new file: its two directories and its header are synced before its first use, and its directory once more when it is deleted.

| Source | Data | Record or small append | File | Total | Does a payment wait for it? |
| --- | ---: | ---: | ---: | ---: | --- |
| Vote journal (one new file a view) | 1 | 3 | 4 | 8 | Yes: before the notarize vote and before the finalize vote leave |
| Marshal: block and certificates by view | 6 | 0 | 0 | 6 | Yes for the block and its notarization (4, two waits at most); the finalization is written beside other work |
| Marshal: finalized blocks and finalizations | 4 | 0 | 0 | 4 | Yes: one wait (all 4 at once), before the block reaches the store |
| Marshal: progress | 0 | 1 | 0 | 1 | No |
| Store: write-ahead log (one new file a block) | 1 | 0 | 4 | 5 | Yes: 4 waits, and the deletion's before the store is free |
| Store: commit point | 0 | 1 | 0 | 1 | Yes |
| Store: history | 1 | 1 | 0 | 2 | Yes: 2 waits |
| Store: state and its sizes | 2 | 1 | 0 | 3 | Yes: 3 waits |
| Store: receipts | 2 | 0 | 0 | 2 | Yes: 1 wait (both at once) |
| **All** | **17** | **7** | **8** | **32** | |

Every kind takes about as long on this drive (p50 2.8 to 3.7 ms at its best, a new vote-journal file's header 3.5 and 5.6 in two recordings), so what counts is how many a payment waits for in a row.

**Check: which of them move the payment p50.** The same run with one source's operations made free:

| Free | n = 7, best (today 504, 530, 541 ms) | n = 7, slow (today 1,612, 1,807, 2,242 ms) |
| --- | ---: | ---: |
| The whole store | 409 ms | 696 ms, and 300 a second instead of 125 to 153 |
| The whole vote journal | 472 ms | 1,984 ms |
| All of marshal | 575 ms | 1,378 ms, 80 a second |

One run each, except today's. The two lower rows are within the spread between runs, or show no gain. At its best, single parts of the store gave 438 ms (state) to 483 ms (WAL data, commit point).

## Options
Each was measured by giving the operations it takes out of the way no time, and all others the drive's recorded times. Payment p50 in ms; two values are two runs. RAM, the floor: 365 at n = 7, 500 at n = 13. Bars: 500 and 600 (decision 0058).

| | n = 7, best | n = 7, slow | n = 13, best | n = 13, slow |
| --- | ---: | ---: | ---: | ---: |
| Today | 504, 530, 541 | 1,612, 1,807, 2,242 | 789, 996 | 3,097, 3,273 |
| **1.** WAL files made ahead | 431 | 1,703 | not run | not run |
| **1 + 2.** and the stores synced at the same time | 413, 421 | 969, 1,251 | 576 | 1,935 |
| **1 + 2 + 3.** and vote-journal files made ahead | 392, 400 | 680, 727 | 558 | 955 |
| **1 + 3 + 4.** publish before the other stores are synced | 399, 400 | 603, 613 | 579 | 833 |
| Committed a second in the slow state: today / 1 + 2 + 3 | | 125 to 153 / 295 to 301 | | 181 to 183 / 299 |

1. **Make the next WAL file ahead of time**, or keep several blocks in a file. A block then waits for one sync there instead of 4, and deleting old files no longer holds the lock. The block's own sync stays where it is. Kestrel's code only; a storage spec change, and a new format version if a file holds several blocks.
2. **Sync history, state, sizes and receipts at the same time**, after the commit point, instead of one after another: one wait instead of 6. (History and sizes each sync their data and then a small record, so without further change it is two; the runs assumed one.) All still finish before the block is published. A crash can then leave any mix of them at the old or the new block, where G4 today relies on a fixed order, so the restart rules and crash tests must cover every mix. Storage spec change.
3. **Make the next vote-journal file ahead of time.** The vote's own sync is untouched and still finishes before the vote leaves; only making the file moves earlier. Commonware's code: a small patch to our copy, or a change upstream. Consensus spec change.
4. **Publish once the WAL entry and the commit point are synced**, and sync the other stores after. **This delays syncs that crash recovery depends on today,** which the owner has ruled out; it is here only to show what that costs: about nothing at the drive's best, and about 100 ms in its slow state.

**Recommended: 1, then 2, then 3,** each its own pull request with the crash tests, measured again after each. 1 and 2 bring n = 7 and n = 13 inside the bar at the drive's best without touching consensus code. 3 is what makes the slow state usable. Not measured: what the drive does when 7 syncs reach it at once, so option 2's gain is the least certain.

Even with all three, the slow state misses the bar. Closing that needs fewer syncs in total or a drive without that state.

## How it was measured
- `scripts/measure.py`: real validators on one PC with emulated home links, 300 transfers a second, 45 s windows after 15 s of load. `scripts/measure/syncshim.c` times and names every `fsync`, `fdatasync` and `RWF_DSYNC` write, the three ways Commonware's runtime makes data durable on Linux.
- "Best": all operations of a validator on this PC's consumer QLC SSD for 60 s, p50 3.2 ms. "Slow": the same drive in the state it falls into after heavy writes, recorded for #134, p50 17.5 ms. A validator with its files in RAM waits those times.
- **Check against the drive:** payment p50 at one validator, the other six in RAM: 398 and 395 ms on the real drive, 407 and 415 ms emulated.
- **#134's drive figures were wrong:** its tool missed the `RWF_DSYNC` writes, 7 of the 32, and a fifth of its "best" recording was in the slow state.

## How far to trust it
- One PC, one drive, one or two runs a cell. In the slow state today's chain is overloaded, so its p50 depends on how long the run is; the committed rate is the steadier figure.
- Up to three runs shared the PC at once, which was at most 43% busy. Runs that met a busier PC were thrown away and repeated.
- Payments sent again after about 10 s are in the figures only if their second copy committed inside the window, so the slowest payments are understated.
- An emulated wait does not slow the others down, as a busy drive would.
