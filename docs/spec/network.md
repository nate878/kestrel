# Spec: network (M1 scope)

Status: draft (M1)
Owner approval: pending

## Purpose

What M1's nodes send each other, on which channel, under which bounds, and how the local devnet runs them. Network input never causes unbounded queues, retries or allocations.

## Scope

**Covers:** channels and message bounds (C), the peer set (PS), transaction submission and pool admission (T), and the local devnet (D).

**Does not cover (owned elsewhere):**
- the validator handshake (handshake spec, S3, parked);
- public nodes, the public ingress and leader forwarding (M2);
- NAT, relays, address rotation and peer discovery (later);
- proof frames (wallet-trust spec), proof ingress (storage spec P2) and sync serving (storage spec Y6).

## Definitions

- **Client**: a non-validator peer that may only submit transactions and request proofs. In M1 it is the devnet's load client.
- **Envelope hash**: SHA-256 over a transaction's exact bytes, signature included. It is used only to drop exact duplicates, never as an ID.
- **Frame limit**: the largest frame a channel accepts. A longer frame is dropped before decoding.

## State and formats

### Channels

| Channel | Frame limit | Per-peer rate | Backlog (all peers) |
| --- | --- | --- | --- |
| votes | Commonware's largest vote encoding | 256/s | 1,024 |
| certificates | Commonware's largest certificate at n = 127 | 64/s | 64 |
| resolver | as certificates | 64/s | 64 |
| block shards | Commonware's largest shard of a `BLOCK_MAX` block | 64/s | 64 |
| backfill | `BLOCK_MAX` + 4,096 | 16/s | 16 |
| sync | 1,048,576 (storage Y6 splits replies to fit) | 16/s | 16 |
| proofs | 128-byte requests (storage P2) | storage P2 | 256, and 200/s across peers (storage P2) |
| transactions | `TX_MAX` | 64/s | 1,024 |

The frame limits for Commonware's own types come from its `max_encode_size` for each type under Kestrel's configuration. A test computes them, so they cannot drift.

## Rules

### Channels (C)

C1. Each Commonware component runs on its own channel, with the frame limit, rate and backlog in the table. A frame over its limit, over the rate or beyond the backlog is dropped undecoded.
- Proved by: unit test `channels_distinct_and_bounded`; sim scenario `m1_flooded_peer` (one peer floods every channel; the others keep finalizing).

C2. Commonware's network message limit is the largest frame limit. Across all channels, frame limit × backlog sums to at most 256 MiB.
- Proved by: unit test `message_limits_cover_every_kind` (each limit is at least the type's `max_encode_size`, certificates at n = 127 included, and the sum is within 256 MiB).

### Peer set (PS)

PS1. Validators take the consensus channels (votes, certificates, resolver, shards, backfill, sync) only from the genesis committee's keys. Clients use the transaction and proof channels only.
- Proved by: sim scenario `m1_client_cannot_vote` (a client's frames on a consensus channel are dropped and it is blocked).

PS2. In M1, peer keys and loopback addresses come from the devnet's configuration (D1). Nothing is discovered.
- Proved by: unit test `devnet_config_loopback_only`.

### Transactions (T)

T1. In M1, the client sends each transaction to every validator. Validators never gossip transactions.
- Proved by: sim scenario `m1_transfers_finalize`.

T2. Before any signature check, a validator drops a transaction that:
- fails to decode;
- has another `chain_id`;
- repeats an envelope hash in its cache;
- names a `recent` block that the validator does not know or that is past its window (execution V2);
- has a nonce outside [account nonce, account nonce + 64);
- would give its sender more than 64 pending transactions.
- Proved by: unit test `admission_before_verification` (one case per item, with no signature check run).

T3. Transactions waiting for a signature check queue up to 4,096, served fairly across peers; beyond that, the arrival is dropped. Checks run under one budget for all peers, 2,000 a second.
- Proved by: unit test `verification_budget` (a saturated queue drops arrivals and keeps each peer's share).

T4. The envelope cache and the verified-ID cache hold at most 100,000 entries each, for at most 10 minutes, and evict the oldest when full. A cached verified ID means a copy with other signature bytes neither evicts nor replaces the original.
- Proved by: unit tests `caches_bounded` (each cache at its cap evicts the oldest), `invalid_copy_cannot_displace_valid`.

T5. The pool holds at most 10,000 transactions and 64 MiB. A new transaction evicts the lowest tip per byte until both caps hold. If it would itself be evicted, it is refused. A transaction leaves the pool when a finalized block includes it, when its sender's nonce passes it, or when its `recent` block's window ends.
- Proved by: unit test `pool_bounds_and_eviction` (the byte cap and the count cap each force eviction).

T6. A peer over its rate is slowed by Commonware's rate limiter. A peer that sends a malformed frame on a consensus channel is blocked.
- Proved by: sim scenario `m1_flooded_peer`.

### Devnet (D)

D1. `kestrel devnet init <dir> --validators n` accepts only an n that consensus W1 admits and that is at most 19 (4, 7, 10, 13, 16 or 19). It writes:
- fresh random consensus keys for each validator, generated for this devnet and never derived from a published phrase (signer K5);
- account keys from a fixed, published test phrase, so test balances are reproducible;
- a genesis with test balances and L = 2⁶³;
- one configuration per node, with its data directory and a loopback address.
It writes into a temporary directory and renames it into place last, so an interrupted init leaves nothing usable. It refuses any non-loopback address.
- Proved by: unit tests `devnet_config_loopback_only`, `devnet_init_admits_w1_sizes`, `interrupted_init_leaves_nothing`.

D2. Before its engine starts, `kestrel node start` checks that its genesis gives the chain ID its stores and signer record hold, and it writes the epoch-0 handoff durably (signer K0). It resumes an existing key only with an intact journal and signer record (signer K1). A damaged journal stops it (signer K2), and a retired key never votes.
- Proved by: unit test `start_refuses_other_genesis`; sim scenarios `sim::signer::damaged_journal_stays_stopped`, `retire_on_missing_partition`.

D3. `scripts/devnet.sh n` runs `kestrel devnet init`, starts n `kestrel node start` processes and the load client, and stops every process on exit.
- Proved by: CI job `devnet_smoke` (n = 4: transfers finalize within 60 s; one node is killed with kill -9 and restarted, and rejoins; the devnet stops and starts again, and resumes).

D4. Validator links in the devnet use the transport that O-N1 settles. Until then the devnet script is not built (decision 0033).
- Proved by: D3's CI job, once O-N1 is settled.

## Failure handling

| Event | Behaviour |
| --- | --- |
| Frame over its limit, rate or backlog | Dropped undecoded (C1) |
| Malformed frame on a consensus channel | Dropped; the peer is blocked (T6) |
| Malformed or inadmissible transaction | Dropped before verification (T2) |
| Verification queue full | The arrival is dropped (T3) |
| Pool full | The lowest tip per byte is evicted (T5) |
| Wrong genesis, damaged journal | The node does not start (D2) |

## Security argument

- **Bounds:** every frame (C1), backlog (C2), queue (T3), cache (T4) and the pool (T5) has a fixed bound, and the backlogs together are within 256 MiB. Network input cannot exhaust memory or CPU.
- **Cheap checks first:** T2 drops duplicates and stale or impossible transactions before the expensive signature check (design, Resource admission).
- **Invalid copies:** the ID cache (T4) stops a forged copy of a valid transaction from blocking it.
- **Role separation:** clients never touch consensus channels (PS1).
- **No key reuse:** each devnet's consensus keys are new, so no published phrase can recreate a key with a fresh journal (D1).

Assumption: Commonware's p2p enforces its per-channel quotas, backlogs and message limit as configured.

## Test plan

Each rule names its proving tests.

## Open questions

- **O-N1 (owner, hard rule):** the transport for the devnet's real processes while S3 is parked.
  - **The conflict:** the hard rule requires the hybrid X25519 + ML-KEM-768 handshake on every validator link, with no classical-only fallback. Consensus V8 also keeps `ValidatorKey`'s p2p verifier returning false until S3's identity code exists. Commonware's stock link at the pin is classical-only (X25519 SAKE), so it cannot carry the devnet without an exception to two hard rules: transport, and composite network-identity signatures.
  - **(a) Recommended: wait for S3.** M1 builds and tests everything else under the deterministic simulation, where links are simulated. The devnet script (D3) is built on S3's handshake once Commonware releases #6030 and #6031. No hard rule changes.
  - **(b) Devnet-only exception.** Commonware's stock link and an Ed25519 p2p identity, behind a cargo feature never enabled in release builds, limited to loopback addresses and test keys. It needs a hard-rule change, approved by the owner and recorded in `CLAUDE.md`.
  - **(c) Pull S3 into M1.** Vendor Commonware's p2p with #6030 and #6031 backported and build the handshake now. It reverses handshake O-H2 (no backport) and adds a vendored crate and S3's work to M1.
  - **Not an option:** a Kestrel upgrader on the pinned `lookup::Network`, which is generic over `Upgrader` (CW `p2p/src/authenticated/lookup/network.rs:32`). Without #6030 the hybrid handshake would have to be written outside Commonware's SAKE, which is custom cryptography (hard rule).

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
- 2026-12-12: after Codex's spec review:
  - every channel's frame limit, rate and backlog is pinned, within 256 MiB together;
  - the verification queue and both caches are bounded;
  - pool eviction holds both caps;
  - each devnet gets fresh consensus keys, sizes follow W1, and start checks the genesis and journal;
  - M2 forwarding is out of scope.
