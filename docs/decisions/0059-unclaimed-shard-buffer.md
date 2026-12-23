# 0059: at most 16 unclaimed shards a peer

Date: 2026-12-22
Status: accepted (the owner asked on 2026-12-22 to lower the 64 if it is safe; the value 16 follows from the measurement below)

## Context
Commonware's shard engine keeps the shards that arrive before consensus names their block, one ring per validator peer, unverified; a full ring drops the shard at its front, usually the oldest (vendored `marshal/coding/shards/engine.rs`, `buffer_peer_shard`). We set 64, the value of Commonware's own tests, without a reason of our own. A faulty peer can fill its ring with shards of the widest frame, 524,508 bytes, for blocks that never exist (Commonware #5223). Network C2 does not count this memory.

Commonware's advice is to size the ring for the number of blocks a node can trail its peers by. Too small a ring drops shards before they are needed, and the node may then have to fetch those blocks whole instead of rebuilding them. If the lost shard is the member's own, from the leader, the member may also not vote to notarize that block (consensus B1). That costs time, bandwidth or one vote, never safety.

**Measured** in the simulator with a temporary probe, not committed. "Lost" counts dropped shards whose block consensus named later.

| Run | Ring | Dropped | Lost |
| --- | ---: | ---: | ---: |
| `t10_t11_n13`: healthy, idle, lossy, TCP-like, 1/3 cut | 64, 16, 8 | 0, 0, 0 | 0, 0, 0 |
| `t10_t11_n7`: the same, first sends, one member off | 64, 8 | 0, 0 | 0, 0 |
| `m1_stall_recover`: 2-minute finality stall, then a restart | 64, 16, 8 | 204, 492, 540 | 0, 0, 0 |
| `m1_staggered_start`, `t9_flooded_slow_leader`, `t5_coded_block_sync`, T6's B2 control | 64 | 0 | 0 |

- `t10_t11_n13` and `t10_t11_n7` print the same figures at every size run.
- In the four scenarios run only at 64, at most 4 shards from the same peer arrived after a shard before its block was named, so a ring of 8 would have lost none.
- **One peer flooding one member** with 100 of the widest shards that decode (524,466 bytes): the process grew by 96,704 KiB at 64 and 71,708 KiB at 16. The difference, 24,996 KiB, is what 48 such shards take (24,584 KiB).

## Decision
**The ring holds 16 shards a peer** (`UNCLAIMED_SHARDS`, `crates/node/src/engine.rs`). No run needed more than 8, so 16 leaves at least twice the room any of them used.

| Worst case at 19 validators, payload bytes | 64 | 16 |
| --- | ---: | ---: |
| One peer | 33,568,512 | 8,392,128 |
| The 6 faulty members tolerated | 201,411,072 | 50,352,768 |
| All 18 peers | 604,233,216 | 151,058,304 |

## Alternatives considered
- **8:** nothing was lost there either, but it leaves no known margin, and the simulator charges no CPU time, so a real node may name blocks later than a simulated one.
- **32:** twice the memory for room no run needed.
- **A limit in bytes:** Commonware has none here, and it would need a larger vendored patch.

## Consequences
- The worst case falls by three quarters. Unit test `unclaimed_shards_are_bounded` pins the figures; Commonware's `issue_5223_regression_peer_buffer_bound` shows a ring never holds more than its size.
- The fastest simulated chain (idle, about 120 ms a block) fills 16 slots in about 2 s (an estimate). A node whose consensus lags its network by more than that may have to fetch the blocks it missed.
- Not measured: real processes. ROADMAP's PR 10 watches block fetches on a loaded node; raise the value if they appear in healthy runs.
