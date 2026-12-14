# kestrel-node

Owns the validator and public-node runtime, sync and the setup wizard.

**Spec:** `docs/spec/network.md` (C1, C2, PS1, D2, T2–T5); `docs/spec/execution.md` AP3–AP6, BP1; `docs/spec/signer.md` K1, K3; `docs/spec/storage.md` G4, G5, R3; `docs/spec/consensus.md` O-C6; decisions 0041, 0043, 0045 and 0047.

## Public interface

- `app::App` (execution AP1–AP5): CW's coded `Application` and marshal's `Reporter`.
  - `App::new(context, store, admission, pause)` starts the delivery task under the node's `context` and returns its handle, which resolves only with a `Fatal`.
  - `propose`:
    - waits for BP1's time;
    - builds on the parent CW names from the pool's candidates (T5's 10,000 at most), through the store writer, which certifies the block before it is returned (requirement 3);
    - on `Missing`, executes the parent's path first, then builds once more.
  - `verify`:
    - waits until the block is at most 1 s ahead of the clock, and stays pending for one more than 10 s behind (BV2);
    - is true once the store certifies the block, false only when the store refuses it, and otherwise pending.
    - CW's coded marshal has already checked the context, the parent link and the height.
  - **Both** read marshal's ancestry only down to the first block whose parent the store holds, or to just above the committed block (AP5; requirement 1). Before each read, and every 50 ms while marshal fetches or after its stream ends, it looks at the store again, so a commit or another certification caching the missing state ends the walk early; a `Missing` on a walk that still looks complete reads one block more. The polling is bounded: marshal keeps at most 16 verifications alive (consensus E1). The pause and the gap are checked again before each fetch and each store call, and before `verify` answers (either verdict), BV2's window too. Both stop while AP4's pause holds, or while the committed block is more than `CATCH_UP_GAP` (64) below marshal's finalized tip (`Update::Tip`).
  - **Delivery:** each `Update::Block` goes to the store's `deliver`, then marshal's acknowledgement, then admission's `committed` with the block's senders (AP3, T5).
- `start` (network D2; decision 0045):
  - `start(context, Config { layout, genesis, votes, charge })`, in order: a voter's `Record::open` (presence only); G4's `Store::open` (never creates); the committed tip's header must carry the genesis body's chain ID (`Stop::OtherChain`); for a voter, K1 for epoch 0 (`Stop::Retired(reason)`, whose message is K5's); the synced entry's finalization decoded (AP6); then the store writer, the record's task and the retention task.
  - It returns `Running { store, chain_id, key, cell, synced }`. `Running::stopped()` resolves with the first `Stop` of the store or the record's task.
  - The record's task writes BINDING for each epoch `cell` rises to (K3).
  - The retention task prunes every 60 s to b = tip − `RT0_HEIGHTS` (72,000: RT0's hour at 50 ms spacing), with `Kept::V2`; a capped b is R3's alarm (error log, `retention_capped` counter).
  - `floor(marshal, synced)` is AP6's pick, the newer finalization by round, or `None` for genesis; the engine calls it.
- `engine` (plan Task 6; decision 0047): `engine(context, &running, key, Config { genesis, admission, timeouts }, Network { votes, certificates, resolver, backfill, shards, peers, blocker })` starts CW's coded marshal with its p2p resolver, the shard engine, `Marshaled` around `App`, and Simplex, under one task whose handle resolves with the `Stop` that ends it (a store error in delivery, or consensus ending).
  - K3: `OwnVotes` wraps the vote sender and `OwnReported` the reporter, both raising `running.cell`. The voter's partition is `journal_partition(chain_id, 0)`.
  - AP6 (`archives::starts`): Simplex's floor is the newer of marshal's newest archived finalization and `running.synced`. Marshal starts from CW's floor start at the newer of `running.synced` and its newest finalization at or below the store's committed height. Only a fresh node, with neither, starts both from genesis: marshal's own height-0 block, or the store's retained genesis header. Neither present then is `Stop::Corrupt`.
  - The genesis body must be the chain `start` checked (`Stop::OtherChain`).
  - O-C6: `pinned_elector()` (round robin, rotating terms), epoch 0 under `FixedEpocher` with L = 2⁶³, `ForwardPolicy::Disabled`, marshal's `max_pending_acks` = 4. `Timeouts::HOME` are the local timeouts.
  - Marshal's partitions start with `marshal`. Its finalized archives are CW's prunable archives in 4,096-height sections, pruned every 60 s below the store's b = committed − `RT0_HEIGHTS` (consensus B4; `archives::prune_marshal`). Its cache uses 256-view sections (F4).
  - A key outside the genesis committee is `Stop::Genesis`.
- `channels` (network C1, C2, PS1): the eight channel ids, `quota(channel)` (the table's per-peer rate at `burst(channel)`: 3 for votes, 1 otherwise; `Limits::queued()` is C2's bound), `Limits::compute(first_member)` (each frame limit from CW's size helpers at n = 127; `max_message()` is `MAX_MESSAGE`), and `Framed`, a receiver that drops frames over its channel's limit before decoding. The engine takes the five `CONSENSUS` channels.
- `own_votes` (signer K3; decisions 0041 D-1, 0043): `OwnVotes<S, D>` wraps the vote channel's sender as a `LimitedSender` whose `check` always succeeds; its checked sender raises the `EpochCell` from each own vote's epoch, then forwards the same bytes and priority to the inner checked sender, or answers not accepted when the inner check refused every peer. `OwnReported<R>` raises the cell for this member's replayed votes. `EpochCell` keeps only the highest epoch; raising it never blocks.
- `limits::raise_nofile()` (network D2; decision 0041, D-4): raises the soft `RLIMIT_NOFILE` to the hard limit (on macOS at most `OPEN_MAX`), refusing a hard limit below `NOFILE_MIN` (4,096). The binary calls it first (PR 9).
- `clock::Pause` (AP4): `Pause::watch(context)` sleeps 1 s at a time and pauses the node for 60 s when the clock went backward or more than 1 s past the sleep (`jumped`). `paused()` is read by the application.
- `block::Block` (decision 0041, D-3): the block CW's coded marshal, shards and Simplex carry, over a Kestrel block's exact bytes.
  - It implements CW's `Block`, `Heightable`, `CertifiableBlock` (context `Ctx`) and `BoundedBlock`, and its codec is CW's length-prefixed bytes up to `BLOCK_MAX`.
  - Its digest is the block digest (protocol P4), the one the store and the certificates use; since the body is bound, the digest names the whole block.
  - `Block::new(bytes, first_member)` refuses bytes that do not decode (P1, P2), a genesis with transactions or a non-zero `context_digest`, whose body is not the one the header binds (execution's `bind_body`: `tx_root` and the context), or whose context is not CW's canonical encoding. Genesis carries no context bytes, and its context is derived from the committee's first member. `Block::genesis` is marshal's start.
- `store::StoreTask` (execution AP3; PR 6 requirement 2): the store's one writer.
  - `new(context, store, chain, first_member, charge)` returns the handle and a receiver that resolves once, with the first store error (`Fatal`), which stops the node. `context` is the node's root context.
  - Each request awaits the store slot's write lock (first in, first out), then spawns its work as a child of the handle's context, never the caller's.
  - `certify(block, ancestry)` gives `Verdict::Certified`, `Refused(reject)` or `Missing { from }` (AP5).
  - `holds(height, digest)` is `Store::holds` under the read lock. No request is scheduled ahead of another: requests run in the order they take the write lock (decision 0042's premise: the writer's work per view stays under half the view time).
  - `build(parent, context, timestamp_ms, pool)` gives `Built::Block`, certified by this store (decision 0038, D-3), or `Refused` or `Missing`.
  - `deliver(block)` (G5) and `prune(b)` (R3, with `Kept::V2`).
  - `shared()` is the store behind its lock, for readers; `published()` and `committed()` give the published tip.
  - In tests and under `test-utils` only, `Charge` is the sim's execution-time charge (D-2), given the store's own count of the blocks a request executed (`Store::executions`); it is called only for a positive count, and not for a request that fails the store.
- `pool` (network T2–T5; decision 0039):
  - `Admission::new(context, params)` holds the T4 caches, the T3 queue, the T5 pool and a `RateLimiter` of `CHECKS_PER_SECOND` (2,000) with a burst of `CHECK_BURST` (2): a verifier woken by the runtime's 1 ms timer keeps the rate, and no second holds more than 2,002.
    - `receive(peer, bytes, store)` runs T2's items in the spec's order against the published tip, returning a `Dropped` naming the item: decode, chain ID, the envelope cache, the verified-ID cache or the pool, `recent` (a committed block in the index that a block on the tip can still name), the sender's leaf and keys, the nonce range (64 ahead), and the sender's 64 in the pool and queue. Then T3's caps apply: 4,096 queued, 256 per peer. The envelope enters its cache only once queued. No signature is checked.
    - `verify_next(store)` takes one transaction under the budget, from the peer after the one served last (round robin), and checks T2's state items again. Then `authorize` checks its keys and signature, the ledger's one check. A valid one enters the verified-ID cache and the pool. It returns `(peer, id, Checked)`, where `Checked` is `Pooled`, `Refused(reason)` or `Stale(dropped)`, or `None` when the queue is empty or the second's budget is spent.
    - `committed(senders, store)`, after each delivered block, gives the pool each sender's new nonce and the tip's time (T5).
    - `candidates()` is the pool for `Store::build`.
  - Store errors come back as `kestrel_execution::store::Error`, which stops the node.
  - `Expiring<K>::new(cap, ttl)` is a T4 cache. `insert(key, now)` returns false for a held key and evicts the oldest at the cap. `contains(key, now)` first drops every entry `ttl` old. Entries are ordered by their own insertion time, so a clock that steps back neither expires an entry early nor keeps one past `ttl`, and at the cap the oldest time leaves first. The caps are `CACHE_ENTRIES` (100,000) and `CACHE_TTL` (10 minutes).
  - `Pool::new()` is T5's pool: at most `POOL_COUNT` (10,000) verified transactions and `POOL_BYTES` (64 MiB, counted as encoded lengths).
    - `insert(tx, recent_ms)` evicts the lowest tip per byte (`ledger::order::Priority`, BP2's comparison; the newest on ties) until both caps hold. It refuses, changing nothing, a transaction that would itself be evicted, and returns `Duplicate` for an ID already held, which stays.
    - `committed(nonces, tip_ms)` removes each listed sender's transactions below its new nonce, and every transaction whose `recent` is out of the window of a block on the tip.
    - `candidates()` gives the pool in arrival order, for `Store::build`.
- `propose::timestamp(clock, parent_ms)` (execution BP1): waits on the runtime's timer until `parent_ms + 50`, then returns the clock's time, but never less than `parent_ms + 50`, even if the clock stepped back during the wait (AP4 pauses the node then). It returns `None` when `parent_ms + 50` overflows `u64` or `SystemTime`. The wait is bounded by consensus: the application runs it inside the proposal, which marshal cancels when Simplex drops it at the leader timeout (PR 6). The store and the ledger never read a clock, so this is the node's.
- `proofs` (storage spec P1–P6; wallet-trust, Proof request and reply):
  - `Service::new(context, store, published)` returns the service and its `Ingress`; `Service::run` runs two builder tasks until every ingress is dropped, or returns the first `Halt` (a store error while reading inputs).
  - `Ingress::admit_frame(len)` drops a frame over 128 bytes and holds all peers together to 200 frames a second (CW's rate limiter). `Ingress::admit(request, b)` answers `expired` for a receipt height outside [b, tip] and `busy` when the queue of 64 is full or proof serving is disabled; otherwise it queues the job and returns where its answer will arrive.
  - `Ingress::receive(frame, b)` is P2 on a frame. A frame over the bound or the rate, shorter than 5 bytes or of another version is `Received::Dropped`. Any other malformed frame, and `expired` or `busy` at once, is `Received::Answer(frame)`. Otherwise the request is `Received::Queued(Pending)`.
  - `Pending::answer()` awaits the job's `Reply`. `Ingress::reply_frame(pending, reply, certified)` turns it into the frame to send. It leaves the bundle out only when the request named the anchor this proof uses; otherwise `certified(&header)` gives the anchor's `Certified { finalization, committee }`, which the node's consensus side holds (M1 wiring). The committee record must be present exactly when the anchor is terminal (a non-genesis header with a non-zero `next_committee`). A reply over its bound, or with a mismatched committee record, sends nothing and disables proof serving (P5). The disabled flag is checked again after the reply is encoded, just before it is handed off.
  - `Request` (the wallet's `frame::Query`: `State`, `Receipt`), `Reply` (`Proof { anchor, proof }`, `Invalid`, `Expired`, `Busy`), `Halt`, and `Shared`, the store behind an async read-write lock.

## Invariants

- Store writes run one at a time, in arrival order, and never read a clock. Work runs as a task of the node's context: a caller that is dropped or aborted never cancels it, and a caller dropped while waiting for the lock started nothing. A store error leaves the slot empty and fires the stop signal once; every later request is `Fatal` as soon as it takes the lock, without running.
- Start provisions nothing (D2): it creates no store and no record, so missing stores or a voter's missing record stop it every time. A voter's record is found before G4 touches the stores; K1, which may retire the key, runs only after the chain check. G4's recovery, its only repair (D2), and CW's repair of one damaged copy, still run on stores that are then refused for another chain. A node that does not vote opens no record.
- K3's write is off the voting path: raising the cell never blocks, and a failed record write stops the node.
- Proof serving: ingress never touches the store. A job reads its inputs once, under the store's read lock, at the published tip; it builds and checks the proof after releasing it. Every proof is verified with the wallet's own verifier against the header it is sent with before it is sent. A failure, or a response over B1's bound, sends nothing and disables proof serving on the node (a loud alarm; every later request is `busy` until a restart); the node keeps validating. The disabled flag is re-checked immediately before each reply is sent. A store error while reading inputs stops both builders before `run` returns it (the ingress then answers `busy`), and stops the node. A job's 2 s deadline is checked when a builder takes it; a clock that went backwards counts as late. A builder panic stops the process.
- Validator links are always encrypted and authenticated with the hybrid X25519 + ML-KEM-768 handshake, binding chain ID and version.
- Network input never causes unbounded queues, retries or allocations. A consensus frame over its channel's limit is dropped before decoding (C1), and every channel's burst is 1 (votes 3), so CW's transport queues at most 10 × `max_peers` × `MAX_MESSAGE` (C2).
- A panic in any task, Kestrel's or Commonware's, stops the whole process: CW's runtimes do not catch task panics (decision 0047).
- Public nodes never carry votes; they only submit payments and serve blocks, certificates and proofs.
