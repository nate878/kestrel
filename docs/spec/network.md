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
- **Frame limit**: the largest frame a channel accepts. Commonware applies one message limit, `MAX_MESSAGE`, to every channel. The channel's own limit is checked when Kestrel takes the frame from the channel, before decoding.
- **`max_peers`**: Commonware's `max_peers_per_set`. In M1 it is the committee plus 4 clients, at most 23, and the node tracks a single peer set.

## State and formats

### Channels

| Channel | Frame limit | Per-peer rate, burst 1 |
| --- | --- | --- |
| votes | Commonware's largest vote | 256/s |
| certificates | Commonware's largest certificate at n = 127 | 64/s |
| resolver | Commonware's resolver response around a certificate at n = 127 (CW `simplex/limits.rs:14-20`) | 64/s |
| block shards | Commonware's largest shard of a `BLOCK_MAX` block | 64/s |
| backfill | marshal's largest message for a `BLOCK_MAX` block with its certificate (CW `marshal/limits.rs`) | 16/s |
| sync | requests 1,024; replies 1,048,576 (storage Y6 splits replies to fit) | 16/s |
| proofs | requests 128 (storage P2); replies up to `REPLY_MAX` | 16/s, and 200/s across peers (storage P2) |
| transactions | `TX_MAX` | 512/s |

Commonware's own limits come from its size helpers (`max_encode_size`) under Kestrel's configuration. `MAX_MESSAGE` is the largest frame limit. A test computes all of them, so they cannot drift.

## Rules

### Channels (C)

C1. Each Commonware component runs on its own channel, with the frame limit and rate in the table.
- A peer over its rate is made to wait by Commonware, not dropped (CW `p2p/src/authenticated/connection.rs:220-235`).
- A frame arriving at a full channel is dropped.
- A frame over its channel's limit is dropped undecoded.
- Proved by: unit test `channels_distinct_and_bounded`; sim scenario `m1_flooded_peer` (one peer floods every channel with frames of `MAX_MESSAGE`; the others keep finalizing).

C2. Every channel's burst is 1, so Commonware's authenticated transport queues at most `max_peers` frames for it (CW `p2p/src/authenticated/channels.rs:207-236`), each at most `MAX_MESSAGE`. Queued input is therefore at most 8 × `max_peers` × `MAX_MESSAGE`, which must be within 320 MiB at `max_peers` = 23.
- Proved by: unit test `message_limits_cover_every_kind` (each limit is at least its type's largest encoding, certificates at n = 127 and marshal's and the resolver's framing included, and the bound holds); CI job `devnet_smoke` (a flooding peer on real transport leaves the channel queues within the bound; process memory is measured separately in characterization).
- **Scope:** the bound is on channel payloads on the authenticated transport, the only path production input takes. Commonware's simulated network is test-only and queues without bound (CW `p2p/src/simulated/network.rs:1414-1443`). There, the simulation proves liveness under flooding, and Kestrel's own queues (T3–T5) stay bounded.

C3. A sync server answers one request per peer at a time. A reply not sent within 5 s is dropped, and the requester asks another peer.
- Proved by: unit test `sync_serving_bounded`.

### Peer set (PS)

PS1. Validators take the consensus channels (votes, certificates, resolver, shards, backfill, sync) only from the genesis committee's keys. Clients use the transaction and proof channels only.
- Proved by: sim scenario `m1_client_cannot_vote` (a client's frames on a consensus channel are dropped and it is blocked).

PS2. In M1, peer keys and loopback addresses come from the devnet's configuration (D1). Nothing is discovered.
- Proved by: unit test `devnet_config_loopback_only`.

### Transactions (T)

T1. In M1, the client sends each transaction to every validator. Validators never gossip transactions.
- Proved by: sim scenario `m1_transfers_finalize`.

T2. Before any signature check, a validator checks a transaction against its published tip's state and drops one that:
- fails to decode;
- has another `chain_id`;
- repeats an envelope hash in its cache (an envelope enters the cache only once its transaction enters the verification queue, so a drop at capacity never blocks a retry);
- names a `recent` block that the validator does not know or that is past its window (execution V2);
- has a nonce outside [account nonce, account nonce + 64), computed with saturating arithmetic;
- would give its sender more than 64 transactions in the pool and the verification queue together.

A queued transaction is checked again against the published tip's state when it leaves the verification queue.
- Proved by: unit test `admission_before_verification` (one case per item, with no signature check run).

T3. Up to 4,096 transactions wait for a signature check, at most 256 of them from any one peer, served fairly across peers. An arrival beyond either cap is dropped. Checks run under one budget for all peers, 2,000 a second.
- Proved by: unit test `verification_budget` (one peer saturating the queue cannot stop another peer's transactions from entering).

T4. The envelope cache and the verified-ID cache hold at most 100,000 entries each, for at most 10 minutes, and evict the oldest when full. A cached verified ID means a copy with other signature bytes neither evicts nor replaces the original.
- Proved by: unit tests `caches_bounded` (each cache at its cap evicts the oldest), `invalid_copy_cannot_displace_valid`.

T5. The pool holds at most 10,000 transactions and 64 MiB. In M1 the count cap binds first (10,000 × 4,040 bytes is under 64 MiB); the byte cap is a ceiling for later, larger types. A new transaction evicts the lowest tip per byte until both caps hold. If it would itself be evicted, it is refused. A transaction leaves the pool when a finalized block includes it, when its sender's nonce passes it, or when its `recent` block's window ends.
- Proved by: unit test `pool_bounds_and_eviction` (the count cap forces eviction, and the byte cap does with a lowered test cap).

T6. A peer over its rate is slowed by Commonware's rate limiter. A peer that sends a malformed frame on a consensus channel is blocked.
- Proved by: sim scenario `m1_flooded_peer`.

### Devnet (D)

D1. `kestrel devnet init <dir> --validators n` accepts only an n that consensus W1 admits and that is at most 19 (4, 7, 10, 13, 16 or 19). It writes:
- fresh random consensus keys for each validator, generated for this devnet and never derived from a published phrase (signer K5);
- account keys from a fixed, published test phrase, so test balances are reproducible;
- a genesis with test balances and L = 2⁶³;
- one configuration per node, with its data directory and a loopback address;
- each node's provisioned stores and signer record (D2).
It writes into a temporary directory and renames it into place last, so an interrupted init leaves nothing usable. It refuses any non-loopback address.
- Proved by: unit tests `devnet_config_loopback_only`, `devnet_init_admits_w1_sizes`, `interrupted_init_leaves_nothing`.

D2. A node is provisioned once, then started any number of times.
- **Provisioning** happens only inside `kestrel devnet init`'s staging directory (D1), before it is renamed into place. There, init creates each node's stores from genesis (`Store::create`), its signer record and its epoch-0 handoff (signer K0). An interrupted init leaves only the staging directory, which the next init removes. No node has run from it, so nothing has voted.
- **`kestrel node start`** never creates or removes anything. It opens the stores, checks their chain ID against genesis, and applies signer K1 before the engine starts. Missing or damaged stores or metadata stop it, so a lost record can never look like a fresh start. A lost signer record or journal retires the key (K1). A damaged journal stops it (signer K2), and a retired key never votes.
- Proved by: unit tests `start_refuses_other_genesis`, `start_never_creates` (an installed directory with any store or record missing stops the node), `interrupted_init_leaves_nothing`; sim scenarios `retire_on_lost_signer_record_after_voting`, `sim::signer::damaged_journal_stays_stopped`, `retire_on_missing_partition`.

D3. `scripts/devnet.sh n dir` runs `kestrel devnet init` only if `dir` does not exist, starts n `kestrel node start` processes from `dir` and the load client, and stops every process on exit. Run again with the same `dir`, it restarts the same devnet.
- Proved by: CI job `devnet_smoke` (n = 4: transfers finalize within 60 s; one node is killed with kill -9 and restarted, and rejoins; the devnet stops and starts again, and resumes).

D4. Validator links in the devnet use the transport that O-N1 settles. Until then the devnet script is not built (decision 0033).
- Proved by: D3's CI job, once O-N1 is settled.

## Failure handling

| Event | Behaviour |
| --- | --- |
| Frame over its limit, or channel full | Dropped undecoded (C1) |
| Peer over its rate | Made to wait (C1) |
| Malformed frame on a consensus channel | Dropped; the peer is blocked (T6) |
| Malformed or inadmissible transaction | Dropped before verification (T2) |
| Verification queue full | The arrival is dropped (T3) |
| Pool full | The lowest tip per byte is evicted (T5) |
| Wrong genesis, damaged journal | The node does not start (D2) |

## Security argument

- **Bounds:** queued frames (C2), the verification queue (T3), the caches (T4) and the pool (T5) each have a fixed bound, so the memory network input can hold is bounded. Rates (C1) and T3's budget bound the CPU it can take.
- **Cheap checks first:** T2 drops duplicates and stale or impossible transactions before the expensive signature check (design, Resource admission).
- **Invalid copies:** the ID cache (T4) stops a forged copy of a valid transaction from blocking it.
- **Role separation:** clients never touch consensus channels (PS1).
- **No key reuse:** each devnet's consensus keys are new, so no published phrase can recreate a key with a fresh journal (D1).

Assumption: Commonware's p2p enforces its per-channel quotas, backlogs and message limit as configured.

## Test plan

Each rule names its proving tests.

## Notes for other specs

- **Storage P2:** the proof channel's queue is Commonware's, `max_peers` frames at burst 1, in place of P2's 256-frame backlog. P2's 128-byte check runs when Kestrel takes a frame from the channel, after Commonware has read it under `MAX_MESSAGE`. Both land with pull request 7.

## Open questions

- **O-N1 (owner, hard rule):** the transport for the devnet's real processes while S3 is parked.
  - **The conflict:** the hard rule requires the hybrid X25519 + ML-KEM-768 handshake on every validator link, with no classical-only fallback. Consensus V8 also keeps `ValidatorKey`'s p2p verifier returning false until S3's identity code exists. Commonware's stock link at the pin is classical-only (X25519 SAKE), so it cannot carry the devnet without an exception to two hard rules: transport, and composite network-identity signatures.
  - **(a) Recommended: wait for S3.** M1 builds and tests everything else under the deterministic simulation, where links are simulated. The devnet script (D3) is built on S3's handshake once Commonware releases #6030 and #6031. No hard rule changes.
  - **(b) Devnet-only exception.** Commonware's stock link and an Ed25519 p2p identity, behind a cargo feature never enabled in release builds, limited to loopback addresses and test keys. It needs a hard-rule change, approved by the owner and recorded in `CLAUDE.md`.
  - **(c) Pull S3 into M1.** Vendor Commonware's p2p, stream and cryptography crates with #6030 and #6031 backported and build the handshake now. It reverses handshake O-H2 (no backport) and adds vendored crates and S3's work to M1.
  - **(d) A Kestrel upgrader on the pinned `lookup::Network`,** which is generic over `Upgrader` (CW `p2p/src/authenticated/lookup/network.rs:32`). Without #6030, it needs a vetted hybrid handshake from outside Commonware. None is pinned, and writing one is custom cryptography (hard rule). It is possible only as an S3 scope change with an approved implementation; feasibility unverified.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
- 2026-12-12: revised after Codex's spec review (`prompts/reviews/m1-specs-codex-findings.md`).
