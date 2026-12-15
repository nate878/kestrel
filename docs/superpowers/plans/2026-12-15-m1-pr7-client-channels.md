# M1 PR 7: the client channels, Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** clients reach a validator only through the transaction and proof channels. A transaction sent over the channel reaches the pool through admission (T2–T5), and a proof request is answered over the channel (storage P1–P6), with the published tip's finalization from marshal. The sim's load client sends over the channel instead of calling each member's admission.

**Architecture:**
- **Two CW networks per validator (D-1):**
  - the **consensus network**, which tracks only the genesis committee and carries votes, certificates, resolver, backfill, shards and sync;
  - the **ingress network**, a second CW authenticated network on its own port, which carries only the transaction and proof channels.
  - A client is never in the consensus network's peer set, so CW's authentication keeps it off every consensus channel (PS1). No Kestrel filter is needed.
- **`node::clients`**, three tasks of the node's context:
  - **transactions:** frames from the ingress network's transaction channel, under C1's limit, go to `Admission::receive` with the published store. The store's read lock is taken first, then admission's, the same order delivery takes them.
  - **the verifier:** one task loops `verify_next`, and sleeps 1 ms whenever it returns `None` (STATUS 6c).
  - **proofs:** a frame goes to `proofs::Ingress::receive`.
    - An immediate answer is sent back at once.
    - A queued request's answer becomes a frame through `reply_frame`. Its `certified` reads the anchor's finalization from marshal (`Mailbox::get_finalization`), and `None` answers `busy` (storage Y6).
    - At most `QUEUE + BUILDERS` (66) answers are awaited at once: ingress answers `busy` beyond its queue, so the receive loop never holds more.
- **`proofs::Service::run`** is spawned beside them. Its `Halt` stops the node, as the store's `Fatal` does.
- **The engine** takes the two ingress channels with the consensus ones and starts `clients` once marshal's mailbox exists.

**Tech Stack:** Rust 2024; Commonware 2026.11.0 with the vendored consensus crate:
- `commonware_p2p::{Receiver, Sender, Recipients}` and the simulated network (two instances in the sim);
- marshal's `Mailbox::get_finalization`;
- the deterministic runtime.

Kestrel crates: `kestrel-node`, `kestrel-execution` (D-2 only), `kestrel-wallet` (read only) and `kestrel-sim`.

**Spec:**
- `docs/spec/network.md` C1, C2, PS1, T1–T6;
- `docs/spec/storage.md` P2, P5, Y6;
- `docs/spec/execution.md` BP2 (D-2 only);
- `docs/spec/wallet-trust.md` RT3 (finalizations kept for the hour);
- decision 0033 (PR 7), decision 0039 (D-1), decision 0041 (D-5), decision 0048;
- STATUS items 6a, 6b and 6c.

ROADMAP.md does not exist in the repository. The PR list in decision 0033 and STATUS item 6 serve as the roadmap.

**Commonware first (process rule 1):**
- **PS1:** CW's authenticated network accepts a connection only from a peer it tracks. The sim's network does the same: it delivers only between peers that track each other (`p2p simulated/network.rs`, `is_connectable`). A consensus network that tracks only the committee therefore keeps clients off it with no Kestrel code.
- **Why not one network with clients as CW's secondary peers.** Three CW behaviours rule it out:
  - Simplex sends votes and certificates to `Recipients::All` (`simplex/actors/voter/actor.rs:398`, `:419`), and secondary peers receive `All` traffic (`p2p authenticated/lookup/mod.rs`, module docs). Every vote would also go to every client.
  - The p2p resolver fetches from secondary peers as well (`commonware-resolver p2p/mod.rs:84`). Marshal's backfill would wait on clients that never answer.
  - On the authenticated transport, a frame on a channel the receiver has not registered ends the connection (`authenticated/connection.rs:218-223`, `InvalidChannel`, which ends the peer actor). A client would have to register every consensus channel just to stay connected.

  Closing these would need a Kestrel filter on each consensus receiver and a rewrite of `All` on each consensus sender.
- **Queues:** the transaction and proof channels are CW's, at burst 1 (C2). P2's 256-frame backlog becomes CW's channel queue, as the network spec's note for storage P2 says.
- **The finalization:** marshal owns blocks and their certificates (process rule 5). The proof bundle reads marshal's stored finalization and keeps no copy.
- **Rate limits:** CW's per-peer quotas (C1) and the existing `RateLimiter`s (T3's budget, P2's aggregate rate). Nothing new.

## The wallet note (owner, 2026-12-15; STATUS 6b)

- **One at a time until the keys commit.** A new account's payments go out one at a time until the first, which carries its keys, is committed (decision 0039, D-1). A replacement for that first payment carries the keys too.
- **Replace by reusing the nonce.** An unconfirmed payment is replaced by sending another with the same nonce, never a new nonce, so at most one of them commits.
  - The replacement must differ in its message (a newer `recent`, or a higher tip). An identical message has the same ID, which T2 drops as already verified.
  - The one left over leaves the pool once its sender's nonce passes it (T5).
- **Today's code:** the load generator already does both. It sends one at a time until the keys are stored, and a stale send goes out again from the committed nonce (`sim/src/load.rs`). PR 7 states it as a client rule (T1) and proves it end to end over the channel.
- **What a replacement does under BP2 today:** see D-2.
- The M2 wallet's `send` follows the same rule (STATUS 6b, carried to M2).

## Owner decisions (approved by the owner on 2026-12-15: D-1, D-2 and D-3; recorded as decision 0052 in 7a)

- **D-1: clients use a separate ingress network.**
  - **What:** a second CW authenticated network, on its own port, carries the transaction and proof channels. The consensus network tracks only the genesis committee.
  - **Why:** it is the design's "separate, rate-limited ingress channel … it never carries votes" (design, Networking), and it gives PS1 from CW's own authentication. The single-network alternative (above) needs two Kestrel wrappers, and still sends every vote to clients.
  - **Spec change:** PS1's text, and C2's bound computed per network (below). Decision 0033's "needs no second network" was about C2's bound, and still holds. The second network is for PS1.
  - **PR 9:** the devnet configuration gains an ingress port per node (D1), and the ingress network uses S3's handshake like the consensus network (hard rule).
  - **Who may connect (owner, 2026-12-15):** CW's authenticated p2p accepts only peers it tracks: a known key, and on the real transport a registered IP (`authenticated/lookup/mod.rs`, module docs; `actors/listener.rs:253-257`). The ingress network holds at most `CLIENT_PEERS` = 4 clients. In M1 a client gets on it only by being listed:
    - **the sim:** the run's client keys are tracked on every member's ingress network, and each client tracks the members;
    - **the devnet (PR 9):** `kestrel devnet init` writes up to 4 client keys with their loopback addresses into the configuration (D1). Each validator tracks them as CW secondary peers (accepted, never dialed), and each client dials the validators. Nothing is discovered (PS2).
    - Nothing new is built for this in PR 7.
  - **Open for M2:** how arbitrary wallets reach the chain. Unknown keys cannot connect to CW's authenticated p2p, and 4 slots do not serve a public. The design routes wallets through public nodes, so the questions are how a public node admits unknown wallets, and how public nodes get onto validators' ingress networks.
  - **M2:** public nodes connect to the ingress network. Its opt-in flag ("a validator can opt in") waits for a user who needs it.
  - **Alternative:** one network, with clients as CW's secondary peers, a receive filter on the five consensus channels, and a sender wrapper that turns `All` into the committee. Rejected: more Kestrel code, for a weaker separation.
- **D-2: a replacement at the same nonce takes effect (BP2).**
  - **Today:** BP2's order queues a sender's transactions by nonce, then by arrival (`ledger/order.rs`). So while the original is pooled and valid, the leader offers it first, and a higher-tip replacement changes nothing. Under congestion the sender's place is ranked by the original's low tip. The replacement lands only once the original leaves the pool: evicted, or its `recent` window ends after 10 minutes.
  - **Proposed:** at one nonce, BP2 offers a sender's highest tip per byte first, then the earliest arrival. This is `Order::new`'s sort key, (nonce, `Priority`) in place of (nonce, arrival). Block validity does not change. It is the leader's choice, and the loser still leaves the pool when the nonce passes it.
  - **Spec change:** BP2, one clause (below).
  - **Alternative:** keep BP2. Replacement is then only a retry for a payment that was dropped everywhere, which is all the load generator needs. A wallet could not raise its tip to get a stuck payment through.
  - **Approved (owner, 2026-12-15):** the proposed order. One change to the sort key plus BP2's clause; block validity is unchanged.
- **D-3: the sim's load client sends over the ingress network.**
  - One client peer per run sends each transfer to every running member's transaction channel (T1).
  - Deleted: `load.rs`'s direct `Admission::receive` and the sim's per-member verify task (decision 0048). The node's verifier task replaces it.
  - The payment proxy is measured from the client's send, so it now includes the client's link. The client's links use the run's network profile. T10's figures move by that link's latency, and the PR reports old and new side by side.

### Spec text this plan adds (lean style)

**Network, Definitions, replacing `max_peers`:**
> - **Networks**: the consensus network, whose peer set is the genesis committee, and the ingress network, a second instance of CW's authenticated p2p on its own port, whose peers are clients (decision 0052). `max_peers` is 19 on the consensus network (D1's largest committee) and 4 on the ingress network.

**Network C2, its bound:**
> Queued input is at most, per network, the sum of its channels' bursts × `max_peers` × its `MAX_MESSAGE`: 8 × 19 × 1,364,224 bytes on the consensus network and 2 × 4 × 524,288 on the ingress network, 211,556,352 bytes in all, within 320 MiB.

**Network PS1, replacing it:**
> PS1. The consensus network tracks only the genesis committee's keys, so a client cannot reach the consensus channels (votes, certificates, resolver, shards, backfill, sync). Clients use the ingress network, which carries only the transaction and proof channels.
> - Proved by: sim scenario `m1_client_cannot_vote` (a client's votes and frames on the consensus network reach no member, and the chain finalizes).

**Network T1, appended:**
> A client sends a new account's payments one at a time until the first, which carries its keys, is committed. It replaces an unconfirmed payment with another of the same nonce, so at most one of them commits.
> - Proved by: sim scenario `m1_replace_by_nonce`.

**Storage P5, its first sentence gains:**
> …or its reply's finalization does not name the anchor it is sent with (`finalized_block`)…
> - Proved by: unit test `bundle_finalization_names_the_anchor`.

**Storage Y6:** unchanged. Proved by: unit test `busy_without_finalization` (with no finalization at the anchor's height in marshal, the reply is `busy`).

**Execution BP2 (D-2), replacing "by tip per byte, highest first, then by arrival":**
> …by tip per byte, highest first, then by arrival. A sender's transactions at one nonce are offered in the same order.
> - Proved by: unit test `same_nonce_highest_tip_first`.

**Removed:** the network spec's note for storage P2 ("Both land with pull request 7"). Storage P2's backlog line now names CW's channel queue.

## Global Constraints

- **Bounds:**
  - no Kestrel queue grows with network input. The proof server awaits at most 66 answers, admission is bounded by T3 and T5, and CW's channel queues by C2;
  - every channel keeps C1's frame limit (`Framed`) and its quota at burst 1.
- **Tasks:** every task is spawned through CW's `Spawner`, as a child of the node's context.
- **Store access:** the client tasks read the store only under its read lock, never across a store write. The lock order is store, then admission.
- **Stops:** a store error in any client task stops the node (`Fatal`), and so does a proof builder's `Halt`. A failed proof self-check disables proof serving only (P5).
- **Code:** no `unwrap`, `expect` or `panic!` on paths from network or disk input. Files stay under about 500 lines. `sim/src/coded/run.rs` (702 lines) is split only if this PR touches it (owner, 2026-12-15).
- **Memory-heavy sim jobs** run one at a time, never alongside the PR suite.

## Review Focus

1. **A flooding client:**
   - **Expected:** other clients' transactions still enter the pool, proofs are still answered, and the chain finalizes.
   - **Tests:** `verification_budget` (existing); sim `m1_flooded_peer`.
2. **A proof whose anchor has no finalization in marshal** (a block finalized implicitly through a later finalization's ancestry, or a tip reached by sync):
   - **Expected:** `busy`, never a bundle without its finalization.
   - **Test:** `busy_without_finalization`.
3. **A finalization that names another block:**
   - **Expected:** nothing is sent, and proof serving is disabled (P5).
   - **Test:** `bundle_finalization_names_the_anchor`.
4. **The store fails while a client task holds its read lock:**
   - **Expected:** the node stops, and nothing is answered from an empty slot.
   - **Test:** `client_tasks_stop_on_store_failure`.

---

Two PRs, stacked. Each builds and passes on its own.

## PR 7a: the client channels in the node (`m1/pr7a-client-channels`, about 400 lines)

### Task 1: the networks and limits (`node::channels`)

- [ ] **Step 1:** test first. `message_limits_cover_every_kind` asserts C2's bound per network: 207,362,048 + 4,194,304 bytes. `channels_distinct_and_bounded` asserts `CONSENSUS` ∪ `INGRESS` = `ALL`, with no overlap.
- [ ] **Step 2:** add `INGRESS = [TRANSACTIONS, PROOFS]` and `CONSENSUS_PEERS = 19`, `CLIENT_PEERS = 4` (replacing `MAX_PEERS`). `Limits::queued` and `max_message` take the network's channel set. Update the module docs: PS1 now comes from the networks' peer sets.

### Task 2: the transaction channel and the verifier (`node::clients`)

- [ ] **Step 1:** tests first.
  - `transaction_frame_reaches_the_pool`: a frame sent on the channel is verified under the budget and becomes a candidate.
  - `verifier_sleeps_when_idle`: with an empty queue, it does no work until a frame arrives.
  - `client_tasks_stop_on_store_failure`.
- [ ] **Step 2:** `clients::transactions(receiver, store, admission)` and `clients::verifier(store, admission)`. A dropped frame (`Dropped`) is counted in a metric and never answered.

### Task 3: the proof channel (`node::clients`, `proofs::frames`)

- [ ] **Step 1:** tests first.
  - `busy_without_finalization`.
  - `bundle_finalization_names_the_anchor`.
  - `proof_round_trip_on_the_channel`: a state and a receipt request; each reply decodes with the wallet's frame decoder, its proof verifies against the bundle's header, and the bundle's finalization names that header.
  - `answers_in_flight_bounded`: 100 requests at once leave at most 66 awaited, and the rest are answered `busy`.
- [ ] **Step 2:** `reply_frame`'s `certified` becomes async and returns `Option<Certified>`. `None` answers `busy` (Y6), and a finalization that does not name the anchor is refused like a failed self-check (P5).
  - In M1, `committee` is always `None`: under L = 2⁶³ no header past genesis is terminal. A terminal anchor stays refused by the existing check.
- [ ] **Step 3:** `clients::proofs(receiver, sender, ingress, marshal)`. `b` is RT0's rule at the published tip (`tip − RT0_HEIGHTS`, saturating), the bound the retention task prunes to. A request pruned after admission is `expired` from inside the job (P4).

### Task 4: wiring (`node::engine`, `node::start`)

- [ ] **Step 1:** test first. `engine_serves_clients` (engine tests): a client on the ingress network submits a transfer and gets a proof.
- [ ] **Step 2:** `engine::Network` gains `transactions` and `proofs` from the ingress network. The engine spawns `clients` and `Service::run` after marshal's init. A client task's `Fatal` or the service's `Halt` resolves the engine's stop.
- [ ] **Step 3:** D-2: `Order::new` sorts each sender's queue by (nonce, `Priority`), with `same_nonce_highest_tip_first` in `kestrel-execution`.
- [ ] **Step 4:** spec text (above), decision 0052, the `kestrel-node` README (public interface: `clients`; invariants: lock order, the 66-answer bound) and STATUS. Run `cargo nextest run -p kestrel-node -p kestrel-execution`, then `-p kestrel-sim` alone, and Clippy. Open the PR. Codex: up to 3 rounds (network input bounds are a hard rule).

## PR 7b: clients in the sim (`m1/pr7b-client-sim`, stacked, about 400 lines changed, net small)

### Task 5: the ingress network and the load client

- [ ] **Step 1:** `sim/src/coded/node.rs`: each member registers `TRANSACTIONS` and `PROOFS` on a second simulated network. Members track the run's clients there, and clients track the members. The consensus network's peer set stays the committee.
- [ ] **Step 2:** D-3: `load.rs` sends each transfer over the channel from one client peer to every running member. Delete the direct `Admission::receive` and the per-member verify task. Keep the payment proxy's arrival time at the send.
- [ ] **Step 3:** run `coded_smoke` and the T10 runs one at a time, and record the figures before and after for the PR.

### Task 6: the scenarios (`sim/src/scenarios/m1_clients.rs`)

- [ ] `m1_client_cannot_vote` (PS1): a client signs a vote for the current view, sends it on the consensus network's vote channel and every consensus channel, and sends frames on its ingress channels. No member's batcher or tap sees the client's frames, and the chain finalizes. Control: with the client added to the consensus network's peer set, its frames arrive.
- [ ] `m1_flooded_peer` (C1, T6): a committee member floods every consensus channel with frames of the consensus network's `MAX_MESSAGE`, and a client floods both ingress channels with frames at that network's `MAX_MESSAGE`. The others finalize, an honest client's transfers finalize, and its proof requests are answered (not all `busy`). The simulated network queues without bound (C2, Scope), so this proves liveness, not memory.
- [ ] `m1_replace_by_nonce` (T1, D-2): a funded account sends a transfer with a low tip, then, before it commits, a transfer with the same nonce and a higher tip, to every member. Exactly one commits, and with D-2 it is the replacement. The other leaves every pool. A second case: a new account's first send, which carries its keys, and a second payment sent before the first commits. The second is dropped (`NoKeys`) until the first commits, and is then admitted.
- [ ] `m1_proof_round_trip`: during a loaded run, a client asks every member for a receipt proof of one of its transfers and a state proof of its account. Each answer is a verified proof or `busy`, never wrong, and at least one member serves each.
- [ ] Update `sim/README.md` and STATUS. Run `cargo nextest run -p kestrel-sim` once, alone. Open the PR. Codex: 1 round (tests).

## Not in PR 7

- **PR 8:** the sync channel and its serving (C3), and the sync channel's flood in `m1_flooded_peer`.
- **PR 9:** the binary's two networks (consensus and ingress ports in D1's configuration, S3's handshake on both), and the devnet's load client.
- **M2:**
  - the wallet's `send` under T1's client rule, and its E2 check of the bundle's finalization;
  - admitting arbitrary wallets (D-1's open question);
  - public nodes on the ingress network, and the validator's opt-in flag.
- **M3:** committee records in proof bundles, for terminal anchors.
