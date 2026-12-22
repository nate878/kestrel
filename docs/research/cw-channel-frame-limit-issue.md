# Upstream issue draft: a message size limit per channel in `register`

For the owner to file on `commonwarexyz/monorepo`. Not filed. Decision 0057 declined patching this in Kestrel. No similar issue or PR was found on 2026-12-22 (searches: `channel message size p2p`, `max_message_size channel`, `p2p register limit`, `inbound mailbox p2p`, `backlog p2p channel`); #5292 and #5498 concern queue capacity and drops, not message size.

---

**Title:** p2p/authenticated: let `register` take a maximum message size per channel, checked before the message is queued

**Body:**

Version: v2026.11.0 (`2a4fd93`). On `main` (`e8a221123`, 2026-12-22) `register`, `deliver` and the mailbox policy still work the same way.

**What happens.** An authenticated network has one size limit, `max_message_size`, for every channel (`p2p/src/authenticated/lookup/config.rs:61`), and it has to fit the largest message of the largest channel. `Network::register` takes a channel and a rate, no size (`lookup/network.rs:155-168`). Each channel's inbound mailbox holds `max_peers × burst` messages, where `max_peers` is `max_peers_per_set × tracked_peer_sets` (`channels.rs:216-226`), and `Inbox::deliver` queues a message of any size up to the network's limit (`connection.rs:219-235`).

So a channel that only ever carries small messages can be filled with messages of the largest size. The receiver can reject them by size only after taking them from the mailbox. An application's worst case for queued input is therefore

`sum over channels of (burst × max_peers) × max_message_size`

even when a channel's largest message is hundreds of times smaller.

**Example.** One network, 19 peers, six channels. Votes are at most 2,620 bytes with a burst of 3; the other channels have a burst of 1 and limits from about 316 KB to 1,364,224 bytes, which is therefore `max_message_size`.

| Worst case queued | Bytes |
| --- | ---: |
| Today: every slot at `max_message_size` | 207,362,048 |
| Every slot at its own channel's limit | 67,952,322 |

The votes channel alone goes from 77,760,768 bytes to 149,340.

**Expected.** An optional limit per channel, enforced before the message enters the channel's mailbox.

**Suggested change.**
- Let a channel be registered with a maximum message size, at most the network's: a third argument to `register`, or a second method if you would rather not break callers.
- Keep it beside the channel's `Quota` in `Channels::receivers`, and compare `data.message.len()` with it in `Inbox::deliver`, before `enqueue`. Both `lookup` and `discovery` go through that function.
- Charge the message to the peer's rate first, as now, so that oversized messages are not a way around it.
- A channel registered without a limit behaves as today.

**Open for you to decide.**
- **Drop or disconnect.** A message over the network's limit already ends the connection. Dropping is the milder choice for a limit per channel, and is all we need.
- **Sending.** `UnlimitedSender::send` asserts on the network's limit. Applying the channel's limit there too would catch local mistakes, but would turn them into panics.
- **Simulated network.** The same option on `p2p::simulated` would let tests cover it.

We would be glad to help with a PR.
