# Reviews: the disk-write measurement (#136)

## Reviewer agent (2026-12-23, on the first version): no High
Seven Mediums, all in the write-up or the emulation, and nine Lows. The emulation gave every kind of operation the same times and charged too little for syncs at once; n = 13 had one run a cell; the waits table and the conditions of changes 1 and 3 were incomplete. All seven fixed: times replayed by kind, every cell run again two or three times, syncing at once checked on the real drive, the text corrected. Low 8 (no test that a send record is on disk before its transfer leaves) is left.

## Codex round 1 (2026-12-23), the only one (measurement): reject
Full answer: `m2-disk-writes-codex-r1-output.md`. All 85 finished runs were checked against findings 1 to 3 and none is affected: every plan item changed operations at every node, no run mixed `--drive` with `--sync-times`, and no height is missing up to the first block after the window.

| # | Severity | Finding | Outcome |
| --- | --- | --- | --- |
| 1 | High | A plan could silently not apply | Fixed with tests: `--plan` needs `--sync-times`; every item must change an operation inside the window at every node that replays times, matched as the shim does |
| 2 | High | `--drive` with `--sync-times` spoils the recording | Fixed with a test: refused |
| 3 | Medium | A missing last block of the window could go unseen | Fixed with a test: the range runs up to the first block after the window |
| 4 | Medium | Operations per payment used a rounded count, and another population at the edges | Fixed: the exact count; the edges are stated as an estimate |
| 5 | Medium | Malformed or oversized recordings and plans were accepted | Fixed with tests: whole lines, bounded values, no sample dropped, at most 99 waits |
| 6 | Medium | Change 1 left out a stop with a WAL file made ahead and still empty | Fixed: a third condition, with its crash test |

Tests it asked for and not added: a failed send-log write, and a failed durability call (the shim returns the call's own result and `errno`).
