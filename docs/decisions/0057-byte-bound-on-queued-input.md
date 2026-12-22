# 0057: queued network input is bounded in bytes per channel

Date: 2026-12-22
Status: proposed (for the owner; not accepted)

## Context
Network C2 bounds queued input by counting every queued frame at its network's `MAX_MESSAGE`: 212,604,928 bytes at 19 validators. Most channels' own frame limits are far smaller (a vote is 2,620 bytes, `MAX_MESSAGE` 1,364,224), but those limits are checked only after a frame leaves the queue, so an oversized frame does occupy it. ROADMAP step 1 asks for a bound in bytes.

**What Commonware v2026.11.0 can do** (paths in `commonware-p2p/src/authenticated/`):
- A channel's mailbox is bounded by frames, burst × `max_peers`, and refuses the arrival when full (`channels.rs:30-36`, `216-226`).
- The only size limit is one per network (`lookup/config.rs:61`). `register` takes a channel and a rate, no size (`channels.rs:207-212`).
- `deliver` knows the frame's channel and length when it queues it, but checks neither against a limit (`connection.rs:219-235`).

So it cannot bound bytes, by total or by channel, without a patch. A received frame is allocated at its own length (`commonware-runtime` `network/tokio.rs:116`), so counting payload bytes is close to the memory held.

## Decision
**Proposed:** the transport drops a frame over its channel's frame limit before queueing it. C2 becomes the sum over channels of burst × `max_peers` × the channel's frame limit.

| | Today | Proposed |
| --- | ---: | ---: |
| Consensus network, 19 peers | 207,362,048 | 67,952,322 |
| Ingress network, 5 peers | 5,242,880 | 2,662,400 |
| Both | 212,604,928 | 70,614,722 |
| Ceiling in C2 | 320 MiB | 80 MiB |

**The patch (Patch 8, estimated at about 25 lines, not written):** a `register` that also takes a frame limit, kept beside the channel's rate, and one comparison in `deliver`, after the peer's rate is charged. Files: `channels.rs`, `connection.rs`, `lookup/network.rs`.

**Its real cost is carrying a second crate.** `commonware-p2p` is about 41,000 lines, unpatched today. It would be vendored like `commonware-consensus`, with both vendor checks extended to it and the patch carried through every Commonware update.

**Recommendation: not now. Keep C2 as it is.**
- The bound already holds. What the patch saves is 142 MB in the worst case, on an 8 GB machine, and only while a node's readers are stalled and peers keep sending the largest frames.
- C2 stays within its 320 MiB up to 30 peers, so up to a committee of 28. D1 stops at 19.
- It is not the largest buffer peers can fill. Behind the shard channel, Commonware's shard engine keeps up to 64 shards per peer that no block has claimed yet (vendored `marshal/coding/shards/engine.rs:1075-1088`; our setting, `crates/node/src/engine.rs:323`). At the widest shard that is 33.6 MB a peer: 201 MB from the 6 faulty members a committee of 19 tolerates, 604 MB if all 18 peers did it. This is from reading the code, not measured. Lowering that setting needs no patch.
- **Revisit** when a committee over 28 is planned, when `commonware-p2p` has to be patched for another reason, or when upstream offers a limit per channel.

## Alternatives considered
- **A byte budget per channel or network,** counted as frames enter and leave: a larger patch in the same crate. A shared budget also lets one peer's large frames crowd out other peers' votes, which needs a fairness rule.
- **Checking sizes in Kestrel's own wrapper around the encrypted stream,** with no patch: it would parse Commonware's private frame layout (`data.rs:42`), and process rule 1 prefers a small patch to a workaround.
- **More networks, grouped by frame size:** each adds a port, a handshake and a connection per peer.

## Consequences
- If accepted: rules added 1 (Patch 8's N1), changed 3 (network C2, consensus F1 and F2), removed 0. Kestrel's check after the queue stays, because the simulated network has no per-channel limit.
- The code pull request then also updates `vendor/README.md`, `crates/node/README.md`, the comment in `crates/consensus/Cargo.toml`, `scripts/devnet-smoke.sh`'s figure, and both vendor scripts, which name one crate today.
- If declined: this record is kept as declined, the spec changes are dropped from the pull request, and ROADMAP step 1 item 2 closes.
- Both bounds count application payload only. They leave out framing, encryption and allocation overhead; the one frame each connection is receiving (payload at most `MAX_MESSAGE`, about 26.7 MB at 18 validators and 4 clients); each connection's 64 KiB read buffer; the shard engine's second mailbox, of decoded shards (10.0 MB); and the unclaimed shards above.
