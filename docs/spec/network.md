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
- **Frame limit**: the largest frame a channel accepts. Commonware applies one message limit, `MAX_MESSAGE`, to every channel. The channel's own limit is checked before the frame is queued (C2) and again when Kestrel takes it from the channel, before decoding; the simulated network has only the second check. The transport cannot tell a request from a reply, so a channel with a limit for each queues frames up to the larger, and a request's own limit applies once Kestrel takes the frame.
- **Networks**: the consensus network, whose peer set is the genesis committee, and the ingress network, a second instance of Commonware's authenticated p2p on its own port, whose peers are clients (decision 0052). Commonware accepts a connection only from a peer it tracks. In M1 a client is on the ingress network only if it is listed: the sim's run lists its clients, and the devnet's configuration lists up to 4 client keys with their loopback addresses (D1).
- **`max_peers`**: Commonware's `max_peers_per_set`. It is 19 on the consensus network (D1's largest committee) and 5 on the ingress network (its 4 clients and the node itself, as Commonware counts it), and each network tracks a single peer set.

## State and formats

### Channels

| Channel | Frame limit | Per-peer rate (burst 1; votes 3) |
| --- | --- | --- |
| votes | Commonware's largest vote | 256/s |
| certificates | Commonware's largest certificate at n = 127 | 64/s |
| resolver | Commonware's resolver response around a certificate at n = 127 | 64/s |
| block shards | Commonware's largest shard of a `BLOCK_MAX` block | 64/s |
| backfill | marshal's largest message for a `BLOCK_MAX` block with its certificate | 16/s |
| sync | Commonware resolver messages, keys `Offer`, `State`, `Pins`, `Blocks`: requests 1,024; replies 1,048,576 (storage Y6) | 16/s |
| proofs | requests 128 (storage P2); replies up to `REPLY_MAX` | 16/s, and 200/s across peers (storage P2) |
| transactions | `TX_MAX` | 512/s |

Transactions and proofs are on the ingress network; the rest are on the consensus network. Commonware's own limits come from its size helpers (`max_encode_size`) under Kestrel's configuration. A network's `MAX_MESSAGE` is the largest frame limit of its channels. A test computes all of them, so they cannot drift.

## Rules

### Channels (C)

C1. Each Commonware component runs on its own channel, with the frame limit and rate in the table.
- A peer over its rate is made to wait by Commonware, not dropped.
- A frame arriving at a full channel is dropped.
- A frame over its channel's limit is dropped undecoded.
- Proved by: unit test `channels_distinct_and_bounded`; sim scenario `m1_flooded_peer` (one peer floods every channel with frames of `MAX_MESSAGE`; the others keep finalizing).

C2. Every channel's burst is 1, except votes', which is 3: a member's own votes in one view (notarize, nullify, finalize), so CW's sender never drops one for its rate. Commonware's authenticated transport gives each channel one mailbox, shared by all peers, of the channel's burst × `max_peers` frames, and drops a frame over the channel's frame limit before queueing it (consensus N1). Queued input is therefore at most the sum over channels of burst × `max_peers` × frame limit: 67,952,322 bytes on the consensus network (19 peers) and 2,662,400 on the ingress network (5), 70,614,722 bytes in all, within 80 MiB. Each network retains one peer set (CW's `tracked_peer_sets` = 1; decision 0054).
- Proved by: unit tests `queues_within_c2` (the real networks' mailbox capacities, each at its channel's frame limit, add up to C2's bound), `oversized_frame_never_queued` (new; the real transport, for every channel whose limit is below its network's `MAX_MESSAGE`, under one deadline for the whole test: with nothing reading, one peer sends on one connection a frame one byte over the limit, then marked frames at the limit until the mailbox's capacity is reached; the transport's received count rises by exactly the frames sent, and the raw channel then yields every marked frame, in order, and nothing else) and `message_limits_cover_every_kind` (each limit is at least its type's largest encoding, certificates at n = 127 and marshal's and the resolver's framing included, and the bound holds); sim (M1 PR 6e): a healthy run drops no own vote at the sender's rate limit; CI job `devnet_smoke` (under a client flooding every node's ingress channels on real transport, every node keeps committing and its memory stays bounded; it does not measure the queues).
- **Scope:** the bound is on channel payloads queued by the authenticated transport, the only path production input takes. It leaves out framing and allocation overhead, the one frame each connection is receiving, and what a component keeps after taking a frame (listed in decision 0057). Commonware's simulated network is test-only and queues without bound. There, the simulation proves liveness under flooding, and Kestrel's own queues (T3–T5) stay bounded.

C3. A sync server serves at most 4 requests at once, from all peers together. Beyond them, or before its store opens, the request gets Commonware's error reply, and the requester asks another peer (decision 0053).
- Proved by: unit test `sync_serving_bounded`.

### Peer set (PS)

PS1. The consensus network tracks only the genesis committee's keys, so a client cannot reach the consensus channels (votes, certificates, resolver, shards, backfill, sync). Clients use the ingress network, which carries only the transaction and proof channels (decision 0052).
- Proved by: unit test `channels_distinct_and_bounded` (the two networks split the channels); sim scenario `m1_client_cannot_vote` (PR 7b: a client's votes and frames on the consensus network reach no member, and the chain finalizes).

PS2. Peer keys and addresses come from the devnet's configuration (D1). Nothing is discovered.
- Proved by: unit test `release_build_refuses_public_address`.

### Transactions (T)

T1. In M1, the client sends each transaction to every validator. Validators never gossip transactions. A client sends a new account's payments one at a time until the first, which carries its keys, is committed. It replaces an unconfirmed payment with another of the same nonce, so at most one of them commits.
- Proved by: unit test `transaction_frame_reaches_the_pool`; sim scenarios `m1_transfers_finalize` and `m1_replace_by_nonce` (PR 7b).

T2. Before any signature check, a validator checks a transaction against its published tip's state and drops one that:
- fails to decode;
- has another `chain_id`;
- repeats an envelope hash or a verified ID in its caches (T4). An envelope enters the cache only once its transaction enters the verification queue, so a drop at capacity never blocks a retry;
- names a `recent` that is not a committed block in the store's index, or whose window ends before a block on the published tip could include it (execution V2; decision 0039);
- comes from a sender with no balance leaf, or with no keys to check its signature against: none stored and none supplied (decision 0039);
- has a nonce outside [account nonce, account nonce + 64), computed with saturating arithmetic;
- would give its sender more than 64 transactions in the pool and the verification queue together.

A queued transaction is checked again against the published tip's state when it leaves the verification queue.
- Proved by: unit tests `admission_before_verification` (one case per item, with no signature check run) and `recheck_on_leaving_the_queue`.

T3. Up to 4,096 transactions wait for a signature check, at most 256 of them from any one peer, served fairly across peers. An arrival beyond either cap is dropped. Checks run under one budget for all peers, 2,000 a second.
- Proved by: unit test `verification_budget` (one peer saturating the queue cannot stop another peer's transactions from entering).

T4. The envelope cache and the verified-ID cache hold at most 100,000 entries each, for at most 10 minutes, and evict the oldest when full. A cached verified ID means a copy with other signature bytes neither evicts nor replaces the original.
- Proved by: unit tests `caches_bounded` (each cache at its cap evicts the oldest), `invalid_copy_cannot_displace_valid`.

T5. The pool holds at most 10,000 transactions and 64 MiB. In M1 the count cap binds first (10,000 × 4,040 bytes is under 64 MiB); the byte cap is a ceiling for later, larger types. A new transaction evicts the lowest tip per byte until both caps hold. If it would itself be evicted, it is refused. A transaction leaves the pool when a finalized block includes it, when its sender's nonce passes it, or when its `recent` block's window ends.
- Proved by: unit tests `pool_bounds_and_eviction` (the count cap forces eviction, and the byte cap does with a lowered test cap) and `pool_leaves_on_nonce_and_window`.

T6. A peer over its rate is slowed by Commonware's rate limiter. A malformed frame on the votes, certificates or shards channel blocks its sender; on backfill and sync, Commonware's resolvers drop it (decision 0053).
- Proved by: sim scenario `m1_flooded_peer`.

### Devnet (D)

D1. `kestrel devnet init <dir> --validators n` accepts only an n that consensus W1 admits and that is at most 19 (4, 7, 10, 13, 16 or 19). It writes:
- fresh random consensus keys for each validator, generated inside each node's signer record for this devnet and never derived from a published phrase (signer K7); init refuses a directory that exists;
- account keys from a fixed, published test phrase, so test balances are reproducible;
- a genesis with test balances and L = 2⁶³;
- one configuration per node, with its data directory, its host and its consensus port (its ingress port is the next one), gathered in `devnet.json` with each node's public key and the genesis file's name. `--host <host:port>`, once per node in order, names them; without it every node is on loopback;
- 4 client keys (decision 0052), composite keys for role `handshake` drawn fresh like the consensus keys: client 0 for the load client, 1–3 for wallets;
- each node's provisioned stores and signer record (D2); every devnet node votes, and a node that does not vote has no signer record (decision 0040).
It creates `dir` itself, exclusively and owner-only, and writes the marker `init-unfinished` in it first and removes it last; nothing loads a directory holding the marker. A host is an IPv4 address (of loopback, only `127.0.0.1`); DNS names are not accepted, since Commonware's resolver bounds neither its answers nor lookups still running after a dial times out (network input rule; for the owner). A node with a host has its ingress at its port + 1; a port is 1 to 65,534, and no two nodes' port pairs overlap on one host. A `devnet.json` without hosts is all loopback, as before. A build without the CLI's `devnet` feature refuses any host that is not a literal loopback address, when it loads `devnet.json` and before it dials, binds `127.0.0.1` and keeps CW's IP check (decision 0054). On a devnet with any non-loopback host, a devnet build's nodes all bind all interfaces (`0.0.0.0`) and turn CW's IP check off: behind NAT or DNS a peer's source address is unknown, and every peer is still authenticated by key (PS1, handshake I1–I3).
- Proved by: unit tests `release_build_refuses_public_address`, `devnet_hosts_in_node_order`, `two_nodes_handshake_over_lan`, `devnet_init_admits_w1_sizes`, `interrupted_init_is_refused`, `concurrent_inits_one_wins`, `devnet_dir_is_owner_only`, `init_draws_fresh_identities` (two inits of the same size share no consensus or client key, and the second refuses the first's directory).

D2. A node is provisioned once, then started any number of times.
- **Provisioning** happens only inside `kestrel devnet init`, while its directory holds the `init-unfinished` marker (D1). There, init provisions each node's signer record (signer K7), builds the genesis from the exported public keys, binds each record to its chain ID (signer K8), and creates each node's stores from genesis (`Store::create`). Epoch 0's handoff is the genesis (signer K0). An interrupted init leaves its directory empty or marked; neither loads, and init refuses it until it is removed by hand. No node has run from it, so nothing has voted.
- **`kestrel node start`** first raises its soft `RLIMIT_NOFILE` to the hard limit (on macOS at most `OPEN_MAX`), and refuses to start if the hard limit is below 4,096 (F4; decision 0041). It provisions nothing: it creates no store and no record. G4's recovery is the only repair it makes. One path, in order: it opens the stores and checks their chain ID against genesis, so a wrong genesis stops it before K1 can retire anything; it applies signer K1, before either network starts, since the handshake signs with the consensus key (handshake I2); it starts the networks; then the engine (AP6). It never syncs: a node whose stores are lost stops (real-network sync is M2's, decision 0054). Missing or damaged stores or metadata stop it, so a lost record can never look like a fresh start. A lost or damaged signer record stops it (signer spec, Signer record, Open), and a lost journal retires the key (K1). A damaged journal stops it (signer K2), and a retired key never votes.
- Proved by: unit tests `nofile_raised_or_refused`, `k1_runs_before_the_network`, `start_refuses_other_genesis` (the voter's key survives), `start_never_creates` (an installed directory with any store or record missing stops the node), `interrupted_init_is_refused`; sim scenarios `m1_signer::retire_on_lost_signer_record_after_voting`, `damaged_journal_stays_stopped`, `retire_on_missing_partition`.

D3. `scripts/devnet.sh n dir` runs `kestrel devnet init` only if `dir` does not exist, starts n `kestrel node start` processes from `dir` and the load client, and stops every process on exit. Run again with the same `dir`, it restarts the same devnet.
- Proved by: CI job `devnet_smoke` (n = 4: transfers finalize within 60 s; one node is killed with kill -9 and restarted, and rejoins; the devnet stops and starts again, and resumes).

D4. Until S3 lands, the devnet's links use the handshake spec's interim transport (B1–B3).
- Proved by: D3's CI job; handshake `two_nodes_handshake_over_loopback`.

D5. **Port mapping.** A node whose own host is a public address (not loopback, private or CGNAT: a devnet on one network maps nothing), once it runs (its first height report), asks the gateway to map both its ports (TCP) to the same external ports, by PCP, then NAT-PMP, then UPnP-IGD, each protocol for both ports or neither (a partial or mismatched set is removed before the next protocol; a removal that fails stops the fallback). Each request is timed alone (2 s), one at a time; no request starts once the attempt could not also clean up within 15 s; replies are read into fixed buffers or capped at 1 MiB (UPnP). UPnP never touches a forward Kestrel did not create (owner, 2026-12-16): it first reads the router's table (at most 16 entries, else UPnP is not used); a forward of the port to another computer fails, one to this computer and port that another made is used but never renewed or removed, and Kestrel's own (its description `kestrel devnet`) is renewed. Leases are asked for 30 minutes; a grant under 2 minutes, or a renewal that moves the port, fails and leaves the last accepted lifetime. They are renewed at half the shortest granted lifetime; a failed renewal maps afresh at the next half-life, a failed mapping 10 minutes later. On SIGINT or SIGTERM the node removes them and exits with failure; a node that stops on its own runs nothing more. A lease whose removal fails, or whose request went unanswered, expires with its lifetime. A failed mapping never stops the node; each change is logged once. `kestrel node check <dir> <i>` maps nothing: it asks the router's public address (NAT-PMP, then UPnP) and reports `✔` for a public one, else what to do (CGNAT `100.64.0.0/10`, a non-public address meaning double NAT, no protocol answering: turn on UPnP or NAT-PMP, manual forwarding last), then a TCP connection to each port of every other node (3 s each, at most 8 at once); exit 1 on any `✗`. The other machine's `node check` is the proof of reachability.
- Proved by: unit tests `natpmp_gateway_cases` (a fake NAT-PMP gateway: PCP refused or silent, then both ports by NAT-PMP, renewed and removed; another external port, a short grant and a renewal that moves the port each fail, the earlier lease removed; a silent gateway within one request's bound), `upnp_leaves_others_forwards_alone` and `reach_classifies_the_external_address`; live, a node in a network namespace with no gateway runs, logs once and exits on a signal. PCP success and the UPnP path need a real router (UPnP's search is multicast): the owner's run.

D6. **Moving a wallet's devnet access (devnet builds only).** `kestrel devnet export --wallet <file> [--client k]` writes, exclusively, owner-only and synced, one JSON file: its kind and version, the client k (2 or 3; never this machine's own, nor the load client 0), the current devnet's genesis, its `devnet.json` and client k's key. `kestrel devnet import <file> <dir>` reads at most 16 MiB (either kind of export), checks it all (kind and version; the genesis decodes; `devnet.json` loads as a devnet build's; the key is the client key `devnet.json` lists as client k) before creating anything, then creates `dir` exclusively and owner-only with the marker `import-unfinished`, writes and syncs the three files and the directories, removes the marker, then writes the selector `~/.kestrel/devnet` naming `dir` and client k, and syncs its directory. Every loader refuses a directory holding `import-unfinished`. The wallet's words are never exported (`wallet restore` on the other machine).

D6a. **Moving a validator (devnet builds only; owner, 2026-12-16, P-8 (a): a dated exception, test keys only, until bind after restart lands).** `kestrel devnet export <i> <file>` moves node i of the current devnet once. It refuses a node on loopback, one marked `moved`, and one that has started: anything in its directory but `store-*`, `signer` and `.hold`, or beyond regular files one level down. It writes the marker `moved` (which `node start` refuses) and syncs, then writes and syncs the owner-only archive (the genesis, `devnet.json` and the node's files; at most 256 files and 6 MiB), then removes everything but the marker. `kestrel devnet import <file> <dir>` checks the archive whole (the genesis through the wallet's checks, `devnet.json`, the index, every path one of a new node's, none twice) before creating anything. It then writes the files behind `import-unfinished`, syncs them and the directories, and removes the marker. It leaves the selector alone. Open gap, accepted: one archive imported twice would vote twice.
- Proved by: unit tests `validator_export_moves_once`, `export_refuses_a_started_node`, `imported_node_has_its_directory`, `import_refuses_unsafe_members`; live, a moved node 3 started from its imported directory and kept pace with the chain.
- Proved by: unit tests `wallet_export_holds_no_validator_key`, `wallet_import_writes_selector`, `import_refuses_existing_dir`, `import_refuses_a_bad_archive`, `interrupted_import_is_refused`.

D7. **Faucet.** On a devnet build, `kestrel faucet <amount>` sends `amount` to this wallet from the test phrase's account 65, which genesis funds for the faucet alone, through `send`'s verified path (H2: `✔` only on a verified, saved receipt; H3 and P3 otherwise). It never sends twice: a lost nonce race or an unconfirmed payment is reported and the person runs it again after `kestrel balance`. A devnet whose genesis has no account 65 is refused: `This devnet has no faucet; create a new one.`
- Proved by: CI job `devnet_smoke` (a faucet payment to an empty wallet is verified).

## Failure handling

| Event | Behaviour |
| --- | --- |
| Frame over its limit, or channel full | Dropped undecoded (C1) |
| Peer over its rate | Made to wait (C1) |
| Malformed frame within its limit | Dropped; on votes, certificates and shards the peer is blocked (T6) |
| Malformed or inadmissible transaction | Dropped before verification (T2) |
| Verification queue full | The arrival is dropped (T3) |
| Pool full | The lowest tip per byte is evicted (T5) |
| Wrong genesis, damaged journal | The node does not start (D2) |
| No port mapping | The node runs; `node check` says what to do (D5) |

## Security argument

- **Bounds:** queued frames (C2), the verification queue (T3), the caches (T4) and the pool (T5) each have a fixed bound, so the memory network input can hold there is bounded. Outside them are the one frame each connection is receiving, its payload at most `MAX_MESSAGE`, and the shards no block has claimed yet, which Commonware's shard engine caps at 64 a peer (decision 0057). Consensus's own state during a finality stall is open finding F6. Rates (C1) and T3's budget bound the CPU it can take.
- **Cheap checks first:** T2 drops duplicates and stale or impossible transactions before the expensive signature check (design, Resource admission).
- **Invalid copies:** the ID cache (T4) stops a forged copy of a valid transaction from blocking it.
- **Role separation:** clients never touch consensus channels (PS1).
- **No key reuse:** each devnet's consensus keys are new, so no published phrase can recreate a key with a fresh journal (D1).

Assumption: Commonware's p2p enforces its per-channel quotas, backlogs and frame limits (consensus N1) and its message limit as configured.

## Test plan

Each rule names its proving tests.

## Notes for other specs


## Open questions

- **O-N1, settled (owner, 2026-12-12): (a); superseded for the devnet by decision 0054** (D4's interim transport until S3). The conflict was real: the pinned stock link is X25519 SAKE only, and consensus V8 keeps the p2p identity verifier returning false until S3.

## Changelog

- 2026-12-12: first draft for M1 (decision 0033).
- 2026-12-12: revised after Codex's spec review (`prompts/reviews/m1-specs-codex-findings.md`).
- 2026-12-14 (M1 PR 4a): T5's tests line.
- 2026-12-14 (M1 PR 4b; owner): T2 names the verified-ID check, the index as what a `recent` may name, and the no-keys drop (decision 0039).
- 2026-12-14 (owner, 6c Codex round 1): D2's start provisions nothing, and G4's recovery is its only repair (replaces "never creates or removes anything").
- 2026-12-14 (M1 PR 6d; owner): the votes channel's burst is 3 (C2), so queued input is at most 10 × `max_peers` × `MAX_MESSAGE` (313,771,520 bytes at 23).
- 2026-12-15 (M1 PR 7a; owner, decision 0052): clients use a separate ingress network for the transaction and proof channels (PS1, Definitions), and C2's bound is per network; T1 states the client's rule for new accounts and replacements.
- 2026-12-15 (M1 PR 8a; owner, decision 0053): the sync channel carries Commonware resolver messages; C3 bounds serving by count across peers, not per peer, and drops the 5 s deadline; T6 names the channels where a malformed frame blocks its sender.
- 2026-12-15 (M1 PR 9a; owner, decision 0054 D-1): D2's provisioning is signer K7, then the genesis from the exported keys, then K8's bind.
- 2026-12-15 (M1 PR 9b; owner, decision 0054 D-2): D4 runs the devnet on the handshake spec's interim transport until S3 lands; O-N1's wait is lifted for the devnet.
- 2026-12-15 (M1 PR 9b-1 code round 1; decision 0054): C2 on the real transport: one retained peer set per network, and the ingress network's `max_peers` counts the node itself (212,604,928 bytes). The ingress network tracks only the node and its clients.
- 2026-12-15 (M1 PR 9b-2; owner): C2's `devnet_smoke` clause states only what it shows, liveness and bounded memory under a flood; the queue bound rests on `queues_within_c2`.
- 2026-12-15 (M1 PR 9b-2; owner, after the fix check): init creates the devnet directory itself, exclusively and owner-only, with an `init-unfinished` marker written first and removed last; an interrupted init is removed by hand (D1, D2). The staging directory and its rename are gone.
- 2026-12-16 (owner, decision 0054): D1 takes a host per node (any address in devnet builds, loopback only in release builds; listen on all interfaces; no IP check); D5 port mapping, D6 moving a wallet's access, D7 faucet (Codex plan rounds 1 and 2).
- 2026-12-16 (owner, decision 0054): D5 option A after M2-1b's process-rule-3 stop (UPnP never touches a forward Kestrel did not create; `node check` maps nothing); D1 IPv4 hosts only for now.
- 2026-12-22 (proposed, decision 0057): C2 bounds queued input by each channel's frame limit, checked before queueing (consensus Patch 8): 70,614,722 bytes in place of 212,604,928.
