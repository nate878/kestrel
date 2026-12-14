# 0038: V2's index of committed headers, and F6's empty-block rule

Date: 2026-12-13
Status: accepted (owner, 2026-12-13, with the M1 PR 3 plan, #72); D-3 amended by decision 0042 (owner, 2026-12-14)

## Context
- **V2:** under D-5 (M1 PR 2 plan), V2 walked parent links through the retained-block archive. That cost up to 12,000 disk reads, header decodes and hashes per block, and it had to be replaced before PR 6.
- **The index's span:** the execution spec gave the in-memory index that replaces the walk "the committed blocks of the last hour".
- **F6:** decision 0037 planned a proposer-only empty-block rule, with K for the owner to choose.

## Decision
- **K = 256** (owner, 2026-12-13). This is about 3.8 GB in the worst case for 256 near-cap fixture blocks on one path, within the 16 GB target (decision 0037; STATUS F6).
- **D-1: the index holds the committed headers of the 12,000 heights up to the committed one,** not an hour.
  - V2 never reads further: a block the store can certify is at least one above the committed height, and its walk stops 12,000 heights below it.
  - R3 already keeps those heights in the archive (`Kept::V2`).
  - The index is about 0.9 MB, and rebuilding it at open takes 12,000 archive reads, against 72,000 entries and reads for an hour.
- **D-2: F6 counts from the store's committed height,** not marshal's latest finalized height.
  - The memory F6 bounds is the path held above the committed block.
  - The committed height is never above marshal's finalized height, so the rule fires at least as early.
  - AP5 already stops proposals while the two differ by more than 64.
- **D-3: a leader certifies the block it built with its own store before proposing it** (AP1; PR 6 requirement 3). The builder is then checked by the code every verifier runs. *Amended by decision 0042:* the build's own step-by-step execution is that check's ledger run, so the leader executes once; every other certification check still runs.

## Alternatives considered
- An index of the last hour: six times the memory and restart reads, for no reader.
- F6 counted from marshal's finalized height: it needs an input from marshal and fires no earlier.
- Caching the builder's executed state directly: it saves one execution, about 33 ms for a near-cap block, but trusts the builder.

## Consequences
- **V2 is memory only:** the walk reads no disk, decodes no header and hashes nothing. A committed height the walk needs that the index lacks is corruption, as it was for the archive.
- **No new check at open:** the index is rebuilt from what the archive holds, with no check of the floor against the window. The owner kept #69's round-2 Medium as is.
- **The leader executes its own block twice.**
- **F6 stays open:** the rule binds only honest leaders until O1 (decision 0037).
