# 0047: the engine's marshal archives, genesis source and channel limits (M1 PR 6d)

Date: 2026-12-14
Status: accepted (decided by Claude on the owner's standing instructions, 2026-12-14; for the owner's review)

## Context
6d builds `node::engine` from the sim's coded node (plan Task 6). Three points were not fixed by the plan or the specs:
- **Marshal's archive sizes.** The template keeps CW's coding-harness values: 10 heights per ordinal section, 1 KiB freezer value sections, 10 views per cache section. CW keeps every section of a journal open (STATUS F4; `commonware-storage ordinal/storage.rs`, `blobs: BTreeMap<u64, _>`). At 4 blocks a second that is a new ordinal file every 2.5 s and a value file for about every block, which breaks decision 0041 D-4's budget (well under 1,024 files) within hours. A section size is fixed for an archive's life (`Archive::init` refuses a mismatch), so it is chosen now.
- **Where genesis comes from after pruning.** Marshal's `Start::Genesis` needs the genesis block, and Simplex's genesis floor its commitment. The store's archive drops height 0 once R3 prunes past it.
- **How frames over a channel's limit are dropped** (network C1), when CW's engines, not Kestrel, take frames from the consensus channels.

## Decision
- **Marshal's archives** keep the template's kind (CW's immutable archives) and its other values, with three sizes changed:
  - ordinal sections of 65,536 heights, as the store's archive (F4): about 5 a day per archive at 4 blocks a second;
  - freezer value sections of 1 GiB, about a thousand maximum blocks;
  - cache sections of 256 views: F6's measured stall, 1,378 blocks above the last finalization and so at least as many views, keeps about 6 open per cache archive for each 1,378 views. Marshal prunes the cache only by whole sections, so up to 256 views more stay on disk.
- **Genesis:** marshal's own height-0 block when its archive holds one (its start must equal it: `ensure_genesis_anchor` asserts so), else the store's retained genesis header. It is needed only when marshal starts from genesis (no synced finalization) or Simplex has no finalization to start from. Neither source holding it then stops the node (`Stop::Corrupt`; for state sync, see PR 8 below).
- **C1's drop:** `channels::Framed` wraps each consensus receiver and drops a frame over the channel's limit before CW's codec sees it.
- **The limits** come from CW's helpers under Kestrel's configuration at n = 127 (`channels::Limits::compute`), pinned in `message_limits_cover_every_kind`: votes 2,620 B, certificates 315,628, resolver 315,642, backfill 1,364,224 (`MAX_MESSAGE`), shards 524,508. C2: 8 × 23 × 1,364,224 = 251,017,216 B, within 320 MiB.

## Alternatives considered
- **Keeping the harness's sizes:** breaks D-4 within hours of load.
- **CW's prunable archives, pruned to RT3's hour through marshal's `prune`:** bounds marshal's disk as well. It changes the template's archive kind and adds a pruning task whose test needs the real node in the sim; left as an open item for the owner (below).
- **Deriving the genesis header from the genesis body:** needs the genesis state root, so a full state build at every start.
- **Leaving C1's drop to CW's decoders:** they decode an oversized frame before refusing it; C1 says it is dropped undecoded.

## Consequences
- Rules: none added or removed. C1, C2, O-C6 and AP6 are implemented as written; `engine_config_is_pinned` moves from the sim to `kestrel-node`, and the sim takes the node's elector and timeouts.
- **Open, for the owner:** marshal's finalized archives are never pruned, so its disk and its open files grow with the chain: about 345 GB and, at 1 GiB value sections, about 338 value and key section pairs a day at full load (Codex 6d round 1, Medium), though B4 needs only RT3's hour. The sizes above slow F4's growth; they do not bound it. Options: (a) prunable archives pruned to b with the store's retention task; (b) keep immutable archives until a later milestone. Pre-launch, either is a recreate of the data directory.
- **Open, for PR 8 (Codex 6d round 1, High):** after a state sync, marshal starts from X's finalization and never holds height 0, and the store's archive holds only b … X. Once X + 2 commits, G2 step 5 drops the synced entry, and the next start needs genesis for marshal's `Start::Genesis`: neither holds it, so the node stops (`Stop::Corrupt`), safely but for good. The fix needs the owner: keep the genesis block where retention cannot remove it, or start marshal from a finalization at or below its processed height. G5's 4 pending acknowledgements decide whether the synced entry outlives marshal's durable processed height. Not reachable before PR 8 wires state sync.
- **Open, for 6e:** every channel's burst is 1 (C2), and CW's sender drops a message to a peer still inside its rate interval (`p2p utils/limited.rs` `check`). Two own votes to one peer within 3.9 ms (256 a second) would lose the second. 6e registers the sim's channels with `channels::quota` and counts votes the sender refuses.
