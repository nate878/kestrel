# Spec: network (M1 scope)

Status: draft (M1)
Owner approval: pending

## Purpose

What M1's nodes send each other, on which channel, under which bounds, and how the local devnet runs them. Network input never causes unbounded queues, retries or allocations.

## Scope

**Covers:** channels and message bounds (C), the peer set (PS), transaction submission and pool admission (T), and the local devnet (D).

**Does not cover (owned elsewhere):**
- the validator handshake (handshake spec, S3, parked);
- public nodes and the public ingress (M2);
- NAT, relays, address rotation and peer discovery (later);
- proof frames and their limits (wallet-trust spec, storage spec P).

## Definitions

- **Client**: a non-validator peer that may only submit transactions and request proofs. In M1 it is the devnet's load client; in M2, public nodes take its place.
- **Envelope hash**: SHA-256 over a transaction's exact bytes, signature included. It is used only to drop exact duplicates, never as an ID.

## Rules

### Channels (C)

C1. Each Commonware component runs on its own channel: votes, certificates, the resolver, block shards, marshal's backfill, state sync, proofs and transactions. Each channel has a per-peer rate quota and a bounded backlog, and a frame beyond the backlog is dropped.
- Proved by: unit test `channels_distinct_and_bounded`; sim scenario `m1_flooded_peer` (one peer floods every channel; the others keep finalizing, and memory stays within bounds).

C2. Commonware's network message limit is at least the largest message of any kind: block shard, backfill, sync response, `REPLY_MAX` and `TX_MAX`. Nothing larger is accepted.
- Proved by: unit test `message_limit_covers_every_kind`.

### Peer set (PS)

PS1. Validators take the consensus channels (votes, certificates, resolver, shards, backfill, sync) only from the genesis committee's keys. Clients use the transaction and proof channels only.
- Proved by: sim scenario `m1_client_cannot_vote` (a client's frames on a consensus channel are dropped and it is blocked).

PS2. In M1, peer keys and loopback addresses come from the devnet's configuration (D1). Nothing is discovered.
- Proved by: unit test `devnet_config_loopback_only`.

### Transactions (T)

T1. In M1, the client sends each transaction to every validator. Validators never gossip transactions. In M2, the public node instead forwards to the next two leaders every 2 s until inclusion or expiry (design).
- Proved by: sim scenario `m1_transfers_finalize`.

T2. Before any signature check, a validator drops a transaction that:
- is over `TX_MAX`, or fails to decode;
- has another `chain_id`;
- repeats an envelope hash seen in the last 10 minutes;
- names a `recent` block that the validator does not know or that is past its window (execution V2);
- has a nonce outside [account nonce, account nonce + 64);
- would give its sender more than 64 pending transactions.
- Proved by: unit test `admission_before_verification` (one case per item, with no signature check run).

T3. Signature checks run under one budget for all peers, 2,000 a second, served fairly across peers. A verified transaction ID is cached, so a copy with other signature bytes neither evicts nor replaces it.
- Proved by: unit tests `verification_budget`, `invalid_copy_cannot_displace_valid`.

T4. The pool holds at most 10,000 transactions and 64 MiB. When it is full, the lowest tip per byte is evicted. A transaction leaves the pool when a finalized block includes it, when its sender's nonce passes it, or when its `recent` block's window ends.
- Proved by: unit test `pool_bounds_and_eviction`.

T5. A peer over its quota is slowed by Commonware's rate limiter. A peer that sends a malformed frame on a consensus channel is blocked.
- Proved by: sim scenario `m1_flooded_peer`.

### Devnet (D)

D1. `kestrel devnet init <dir> --validators n` writes, for 4 ≤ n ≤ 20:
- test keys from a fixed, published test phrase, so no secret is involved;
- a genesis with test balances and L = 2⁶³;
- one configuration per node, with its data directory and a loopback address.
It refuses any non-loopback address.
- Proved by: unit test `devnet_config_loopback_only`.

D2. `scripts/devnet.sh n` runs `kestrel devnet init`, starts n `kestrel node start` processes and the load client, and stops every process on exit.
- Proved by: CI job `devnet_smoke` (n = 4: transfers finalize within 60 s; one node is killed with kill -9 and restarted, and rejoins; the devnet stops and starts again, and resumes).

D3. Validator links in the devnet use the transport that O-N1 settles. Until then the devnet script is not built (decision 0033).
- Proved by: D2's CI job, once O-N1 is settled.

## Failure handling

| Event | Behaviour |
| --- | --- |
| Malformed frame on a consensus channel | Dropped; the peer is blocked (T5) |
| Malformed or inadmissible transaction | Dropped before verification (T2) |
| Backlog full | The frame is dropped (C1) |
| Pool full | The lowest tip per byte is evicted (T4) |
| Peer over its quota | Slowed by the rate limiter (T5) |

## Security argument

- **Bounds:** every queue (C1, T4), every check budget (T3) and every message (C2) has a fixed bound, so network input cannot exhaust memory or CPU.
- **Cheap checks first:** T2 drops duplicates and stale or impossible transactions before the expensive signature check (design, Resource admission).
- **Invalid copies:** the ID cache (T3) stops a forged copy of a valid transaction from blocking it.
- **Role separation:** clients never touch consensus channels (PS1).

Assumption: Commonware's p2p enforces its per-channel quotas, backlogs and message limit as configured.

## Test plan

| Rules | Tests |
| --- | --- |
| C1, C2 | `channels_distinct_and_bounded`, `message_limit_covers_every_kind`, sim `m1_flooded_peer` |
| PS1, PS2 | sim `m1_client_cannot_vote`, `devnet_config_loopback_only` |
| T1–T5 | the unit tests named; sim `m1_transfers_finalize`, `m1_flooded_peer` |
| D1–D3 | `devnet_config_loopback_only`; CI `devnet_smoke` |

## Open questions

- **O-N1 (owner, hard rule):** the transport for the devnet's real processes while S3 is parked.
  - **The conflict:** the hard rule requires the hybrid X25519 + ML-KEM-768 handshake on every validator link, with no classical-only fallback. Consensus V8 also keeps `ValidatorKey`'s p2p verifier returning false until S3's identity code exists. Commonware's stock link at the pin is classical-only, so it cannot carry the devnet without an exception to two hard rules: transport, and composite network-identity signatures.
  - **(a) Recommended: wait for S3.** M1 builds and tests everything else under the deterministic simulation, where links are simulated. The devnet script (D2) is M1's last pull request, built on S3's handshake once Commonware releases #6030 and #6031. No hard rule changes.
  - **(b) Devnet-only exception.** Commonware's stock link and an Ed25519 p2p identity, behind a cargo feature never enabled in release builds, limited to loopback addresses and test keys. It needs a hard-rule change, approved by the owner and recorded in `CLAUDE.md`.
  - **(c) Pull S3 into M1.** Vendor Commonware's p2p with #6030 and #6031 backported and build the handshake now. It adds a vendored crate and S3's work to M1.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
