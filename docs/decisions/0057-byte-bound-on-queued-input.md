# 0057: no tighter byte bound on queued network input for now

Date: 2026-12-22
Status: declined (owner, 2026-12-22): network C2 stays as it is

## Context
Network C2 bounds queued input by counting every queued frame at its network's `MAX_MESSAGE`: 212,604,928 bytes at 19 validators. The channels' own frame limits are smaller, votes' most of all (2,620 bytes against 1,364,224), but they are checked only after a frame leaves the queue, so an oversized frame does occupy it. ROADMAP step 1 asked for a bound in bytes.

**What Commonware v2026.11.0 can do** (paths in `commonware-p2p/src/authenticated/`):
- A channel's mailbox is bounded by frames, burst × `max_peers`, and refuses the arrival when full (`channels.rs:30-36`, `216-226`).
- The only size limit is one per network (`lookup/config.rs:61`). `register` takes a channel and a rate, no size (`channels.rs:207-212`).
- `deliver` knows the frame's channel and length when it queues it, but checks neither against a limit (`connection.rs:219-235`).

So it cannot enforce a byte budget, or a channel's own frame limit before queueing, without a patch.

## Decision
**Declined: dropping a frame over its channel's frame limit before queueing it,** which would make C2 the sum over channels of burst × `max_peers` × the channel's frame limit.

| Bytes | C2 today (kept) | Declined |
| --- | ---: | ---: |
| Consensus network, 19 peers | 207,362,048 | 67,952,322 |
| Ingress network, 5 peers | 5,242,880 | 2,662,400 |
| Both | 212,604,928 | 70,614,722 |

- **The cost is a second patched crate.** The patch itself is about 25 lines (an estimate, not written): a `register` that also takes a frame limit, and one comparison in `deliver`. But `commonware-p2p`, about 41,000 lines, would have to be vendored like `commonware-consensus`, and the patch carried through every Commonware update.
- **The gain is small.** C2 already holds. The patch would save at most 142 MB on an 8 GB machine, and that only with every queue full of the largest frames.
- **C2 has room.** It stays within its 320 MiB up to 30 peers, so up to a committee of 28. Network D1 stops at 19.

**Instead:** ask Commonware for the limit (`docs/research/cw-channel-frame-limit-issue.md`, for the owner to file).

## Alternatives considered
- **A byte budget per channel or network,** counted as frames enter and leave: a larger patch in the same crate. A shared budget also lets one peer's large frames crowd out other peers' votes, which needs a fairness rule.
- **Checking sizes in Kestrel's own wrapper around the encrypted stream,** with no patch: it would parse Commonware's private frame layout (`data.rs:42`), and process rule 1 prefers a small patch to a workaround.
- **More networks, grouped by frame size:** each adds a port, a handshake and a connection per peer.

## Consequences
- No rule or code changes. ROADMAP step 1 item 2 is closed.
- **Revisit** when a committee over 28 is planned, when `commonware-p2p` has to be patched for another reason, or when Commonware offers the limit.
- C2 counts application payload in the channel queues only. It leaves out framing and allocation overhead; the one frame each connection is receiving (payload at most `MAX_MESSAGE`, about 26.7 MB at 18 validators and 4 clients); each connection's 64 KiB read buffer; and what a component keeps after taking a frame. The largest of those found is the shard engine's buffer of shards no block has claimed yet: 64 a peer by our setting (`crates/node/src/engine.rs:323`), to be measured and set in its own pull request.
