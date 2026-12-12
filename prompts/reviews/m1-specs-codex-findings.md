# Codex spec review: M1's specs

Prompt: `prompts/reviews/m1-specs-codex.md` (spec mode), run read-only with the Codex CLI on branch `m1/specs`.

## Round 1 (commit ee6368f), verbatim

## Verdict: Reject

The coded block format and certification path need changes before implementation. The arithmetic checks out for the draft layout. A transfer is **2,662 bytes**, or **4,040** with first-send keys. With framing, 393 minimum-size transfers occupy 1,047,997 bytes and 394 exceed 1 MiB. The key record is **1,379 bytes**. A plain transfer with no tip or creation fee costs **2,762,000 base units**, or **0.002762 KSTL**. The proposed creation fee is about 10.86 times that.

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Protocol Header/B, execution BV1 | The block cannot supply the embedded context required for coded certification without prior `verify`. A proposer index supplies only the leader. | Pinned `CertifiableBlock` requires the digest to bind context. `simplex::Context` carries round, leader and parent view/commitment. `Marshaled::certify_from_embedded_context` uses it. | Specify canonical, digest-bound context bytes, including genesis handling. In live `verify`, map CW’s `Context.leader` to committee order. Bind recovery to the certified round and pinned elector. Recheck sizes. |
| High | Execution BV2–BV3, BP1 | No callback contract gates finalize on execution and WAL sync. Coded marshal can certify without prior `verify`, and its cache sync alone does not establish G1. BV2 leaves clock-dependent verdicts ambiguous on that path. | `marshal/coding/marshaled.rs:468–506, 516–602, 1118–1133`, consensus B3, storage G1. | Specify cancellation-safe `propose` against the supplied parent, and make every certification success depend on G1. Isolate live clock admission using CW `Clock`, including the design’s clock-jump abstention. Keep execution, replay and finalized delivery clock-free. |
| High | Execution V2, network T2/T4 | A retained finalized index alone misses speculative ancestors. Local finality knowledge and pruned history can change the verdict. Strictly increasing milliseconds still allow up to 599,999 eligible ancestors. | CW `simplex::Context.parent` can be certified but unfinalized. Design names a finalized reference. Storage G4/Y5 recover different retained prefixes. | Define one bounded parent-relative lookup covering speculative and committed ancestry across restart and sync. Resolve the design discrepancy explicitly and keep local finality and pool admission out of execution validity. |
| High | Network C1–C2, T2–T4 | The 10-minute envelope cache, verified-ID cache and verification waiters lack caps. One eviction may leave the pool over its byte cap. Channel and aggregate budgets remain unspecified. | Pinned p2p `authenticated/channels.rs` has a shared inbound mailbox per channel after per-peer throttling. Storage P2 separately requires 128-byte proof requests, a 256-frame backlog and 200/s aggregate admission. | Pin capacities, rates and overflow behavior. Apply per-kind frame bounds before decode and set the global cap from all encoded types, including certificates. Evict until both pool caps hold or reject the arrival. |
| High | Network D1–D2, genesis and restart | A published fixed phrase permits recreating consensus keys with fresh journals. `init` and resume have no durable identity contract. D1 also accepts committee sizes W1 rejects. | Signer K0–K2/K5 and `CLAUDE.md`. W1 permits 4, 7, 10, 13, 16 or 19 within D1’s range. Storage Q1 checks format compatibility. | Generate fresh test consensus keys for new devnets. Resume existing keys only with intact stores and journals. Pin and check genesis before voting, make epoch 0 durable, and enforce W1 at init. |
| Medium | Protocol P1/P2/P5, execution A1/E3–E4 | Genesis omits explicit epoch/activation and key/address checks. State rules omit flag/record disagreement, tip-credit timing and whether `fee_paid` includes tips. A zero sender in the tip receipt needs defined H5 treatment. | Wallet E3/H5, crypto A1, execution F1. The reserved rotation payload alone is 9,245 bytes under signer, above `TX_MAX`. | Add exact genesis checks and bounded decoding. Halt on inconsistent stored records. Specify checked nonce/credit arithmetic, tip credit once after transfers and full cost in `fee_paid`. Mark `TX_MAX` as M1-only. |
| Medium | Storage O-S4/G4/G5, decision 0033 PRs 2–9 | The blanket WAL replacement conflicts with Y5’s header-only synced entry. PR2 needs V2 before PR3, and PR3 needs an input before PR4. PR6 inherits unresolved sync retention and omits K2. | Storage Y5.4/G4 and STATUS item 7. | Specify WAL layouts by kind. Put correct V2 in PR2 and optimize in PR3 against a transaction slice. Resolve retention before wiring sync. Include K2 and G4→G5 recovery before opening service. Future PR buildability is **unverified**. |
| Medium | Network O-N1, decision 0033 | The stock-stack conflict is real. The options omit using the pinned `lookup` transport interface with a compliant upgrader. | Pinned SAKE uses X25519 and V8 fails closed. Pinned `lookup::Network` is generic over `Upgrader`. | Keep the S3 gate. A compliant upgrader is an owner-approved S3 scope change whose feasibility is **unverified**. Option (b) requires changing hard rules. Option (c) changes handshake P1 and assumes dependency work beyond p2p. |

## Missing tests

- Finalize release after G1 sync, including no-prior-`verify`, WAL failure and a crash before commit or acknowledgement.
- Same V2 verdict across forks, pruning, state sync and restart. Check clock skew and day-old replay.
- Genesis and restart with wrong chain, interrupted initialization, damaged journal and retired key.
- Duplicate spend across blocks, nonce overflow, and H5 reconciliation when sender, recipient and payout coincide.
- Saturate both dedupe caches and the verification backlog. Exercise byte-cap eviction and oversized proof ingress.

## Anything to simplify

- Drop M2 forwarding from network T1 and use the proving tests beside each rule as the test plan.
- Keep the script in PR8 and characterization in PR9. Remove “last pull request” wording and update the characterization workload to 4,040-byte first sends.
## Round 1 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | The block cannot supply the embedded context that coded certification needs | **Fixed.** Checked against the pin: `CertifiableBlock` requires the digest to bind the context (CW `consensus/src/lib.rs:96-104`), and `certify_from_embedded_context` verifies against it (CW `marshal/coding/marshaled.rs:516-602`). Protocol: the block carries Commonware's `simplex::Context` bytes after the header, and a header `context_digest` (replacing `proposer`) binds them. Genesis has a fixed context. `MAX_TXS` is recomputed with the framing and becomes 392. Execution BV1 checks the context's leader against the pinned elector, and the payout comes from it. |
| 2 | High | Nothing gates finalize on execution and the WAL sync; BV2's clock use is ambiguous | **Fixed.** Execution gains AP1–AP4. `propose` is cancellation-safe. `verify` answers true only after `Store::certify` (G1) on both the live and the embedded-context path, proved by `m1_certify_after_wal_sync`. Clock reads use CW `Clock` and are confined to `verify`. Clock-jump abstention follows the design. |
| 3 | High | V2's finalized index misses speculative ancestors; the window is unbounded in blocks | **Fixed.** V2 is defined on the block's own ancestry, independent of local finality, pruning and sync, with the design's "finalized block" discrepancy resolved in the rule. A 50 ms minimum block spacing (BV1, BP1) bounds the window to 12,000 blocks; the design's 250 ms block time never meets it. The lookup covers the WAL's certified blocks and RT0's retained hour. |
| 4 | High | The caches and the verification queue have no caps; eviction can leave the pool over its byte cap; channel budgets unspecified | **Fixed.** Network: a channel table pins each frame limit (from Commonware's `max_encode_size`, certificates at n = 127), rate and backlog, within 256 MiB together (C1, C2). The verification queue (T3) and both caches (T4) are capped, and eviction runs until both pool caps hold (T5). Proof ingress keeps storage P2's numbers. |
| 5 | High | A published phrase lets anyone recreate consensus keys with fresh journals; init and resume have no identity contract; D1 accepts sizes W1 rejects | **Fixed.** D1 makes fresh random consensus keys for each devnet; only account keys come from the published phrase. It admits only W1's sizes, and an interrupted init leaves nothing. D2: start checks the genesis against its stores and signer record, writes K0 durably, and stops on K2. |
| 6 | Medium | Genesis checks, record consistency, tip timing and `fee_paid` are unstated; `TX_MAX` is below the rotation payload | **Fixed.** P5 lists every genesis check (epoch 0, activation 1, keys hash to accounts). A1 makes a flag disagreeing with the key record corruption. E3 credits tips once at the block's end, with checked arithmetic. `fee_paid` is the whole cost. The tip receipt's sender is zero. `TX_MAX` is M1's value. |
| 7 | Medium | The WAL replacement conflicts with Y5; the PR order is wrong; PR 6 misses K2 and G4→G5 | **Fixed.** The WAL entry layouts are given by kind (kind 1 keeps Y5's form). PR 2 has V2 by direct ancestry walk; PR 3 adds the index and builds from a slice; PR 4 feeds it. PR 5 includes K2. PR 6 runs G4 and G5 and checks genesis before serving. Retention is RT0's hour (decision 0033). |
| 8 | Medium | O-N1 omits a compliant upgrader on the pinned `lookup` transport | **Answered in the spec.** `lookup::Network` is generic over `Upgrader` (CW `p2p/src/authenticated/lookup/network.rs:32`). Without #6030 the hybrid handshake would sit outside Commonware's SAKE, which is custom cryptography, so it is listed as not an option. Option (c) now says it reverses handshake O-H2. |
| — | Simplify | Drop M2 forwarding from T1; the test plans repeat the rules; "last pull request" wording; the characterization workload | **Applied.** Each spec's test plan now says that each rule names its proving tests. |

## Round 2 (commit c4fc1ec), verbatim

## Verdict: Reject

The proposer’s certification path still bypasses the execution WAL. The pinned transport also cannot enforce the stated queue and frame limits as configured.

The revised arithmetic checks out. A transfer is **2,662 bytes**, or **4,040** with first-send keys. A key record is **1,379 bytes**. `MAX_TXS` is now **392** with the embedded context, giving **393** receipts including the tip receipt. A plain transfer costs **2,762,000 base units** with no tip or creation fee. The creation fee is **10.86×** that cost.

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Execution AP1–AP2, consensus B3 | A proposer can release a finalize vote before its block reaches the execution WAL. Its own staged proposal has a third certification path. | Vendored `marshal/application/build.rs:225–268` calls `propose` and stages the result. `gates.rs:224–255` returns true after marshal’s cache sync without calling application `verify`. | Gate every successful certification, including the proposer’s, on G1. Make the store operation cancellation-safe and serialize it with delivery. |
| High | Execution BV2/AP2/AP4 | Temporary clock or capacity failures become definitive false verdicts. A committee-wide forward clock step can also leave all nodes waiting for fresh finality while abstaining. | CW `Application::verify` requires pending for abstention and reserves false for permanent invalidity. The pinned Tokio `Clock::current` and governor `now` both read wall time. | Specify a simulation-controlled monotonic source, pending or cancellation for temporary refusal, and a recovery condition that works after a committee-wide jump. Keep G4/G5 clock-free. |
| High | Network C1–C2/T6, storage P2 | The table’s caps do not describe the actual transport. Full backfill replies can be dropped, and the 256 MiB calculation understates queued bytes. | Pinned `channels.rs:207–236` derives mailbox capacity from peers × burst and uses a global frame cap. `connection.rs:220–235` waits on rate limits. Vendored `marshal/limits.rs:15–22` includes a certificate and resolver framing in backfill. | Use CW’s full-message bounds and account for actual mailboxes. Specify where per-kind limits and proof admission run, including the 128-byte ingress limit and `REPLY_MAX` egress. |
| High | Protocol Block/P5, execution genesis, network D2 | The synthetic all-zero genesis parent commitment fails codec validation. The actual genesis commitment and bootstrap limits are unspecified. | The pinned coding config decodes two nonzero shard counts. `sim/src/coded/{block,node}.rs` already constructs valid synthetic commitments. `Store::create` checks G1’s limits, which cannot hold the changes from 2²⁰ genesis accounts. | Pin the existing simulation construction, require M1’s L and zero genesis transactions, and bound genesis to a bootstrappable size. Specify first-start recovery across store creation, K0 and signer initialization. |
| Medium | Execution BV1/AP2–AP3 | Embedded-context equality is tautological during recovery. The certified round and parent view are unchecked there. AP3 also names `finalize`, which refuses a block absent from the execution WAL. | Vendored `marshaled.rs:576–602` passes the block’s own context. `Store::deliver` implements G5 for blocks the node missed. | Bind recovery to CW’s actual certification round and certified parent metadata. Route finalized updates through `deliver` and acknowledge only after success. |
| Medium | Execution V2, 0033 PRs 2–3/6–7 | The ancestry rule is deterministic, but the lookup and sync contract is incomplete. An old candidate can need entries already dropped from a tip-relative index. Y6 leaves framing, queueing and deadlines to M1. | V2’s tuple omits parent links. Storage R3 and STATUS item 7 still leave discovery of b at X open. | Define the authenticated parent walk and unavailable-versus-corrupt cases. Resolve b before sync wiring. Land bounded sync ingress before the first PR that exercises catch-up. |
| Medium | Protocol P6, execution E4, 0033 PR1 | Using typed CW context in protocol pulls in storage and runtime on native targets. The tip receipt also lacks a wallet rule treating its zero sender as absent. | Vendored consensus `Cargo.toml:187–193`. Wallet H5 subtracts `amount + fee_paid` for matching senders. | Keep typed CW decoding in the consensus adapter with one canonical byte encoding. Reserve tip type `0x0000` and specify its H5 handling. |
| Medium | Network O-N1, 0033 PRs 8–9 | The conflict is real under V8 and the transport rule. Option (b) violates fixed rules, and (c) omits the stream and crypto dependencies. | Pinned `lookup::Network` accepts an `Upgrader`. Stock SAKE is classical and V8 fails closed. Handshake P1 parks S3 pending both upstream changes. | Keep the simulation path and S3 gate. A compliant upgrader using an approved, vetted hybrid implementation is a possible S3 scope change. Its feasibility and the nine future PRs’ independent buildability are **unverified**. |

Round 1’s fixes hold for live leader binding under O-C6, message-hash IDs, key ownership and nonce replay, end-of-block tip credit, bounded caches and pool eviction, fresh test consensus keys, and the kind-1 WAL layout. With checked arithmetic, supply falls by burned fees alone. T2 still needs a named admission view and checked nonce-range arithmetic. T3 needs a per-peer queue share as well as fair service.

## Missing tests

- Proposer finalize release with WAL sync blocked or failed, plus cancellation during certification and crash before delivery acknowledgement.
- Wrong embedded round or parent view, temporary abstention, and a whole-committee clock jump.
- First child after genesis, maximum supported genesis, and restart at each first-start durability boundary.
- Maximum certified backfill, oversized proof ingress, and one peer saturating admission while another still enters.

## Anything to simplify

- Reference CW’s size helpers and one authoritative retention rule. Remove claims that 50 ms spacing never binds and that fixed queue caps alone prevent resource exhaustion.
- Keep one characterization workload definition. STATUS item 9 still says 3,950 bytes.
## Round 2 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | The proposer's own block certifies without application `verify`, bypassing G1 | **Fixed.** Confirmed at the pin: `build.rs:225-268` stages the proposal, and `gates.rs:224-255` resolves on marshal's persistence. AP1 runs `Store::certify` inside `propose` and returns the block only after the WAL sync. AP3 makes all `Store` calls run on one task, in order. |
| 2 | High | Temporary clock or capacity failures become false verdicts; a committee-wide clock jump deadlocks | **Fixed.** Confirmed: CW reserves false for permanent invalidity (`consensus/src/lib.rs:186-206`). AP2 has three verdicts, staying pending for BV2's window, an uncertified parent and the WAL's speculative bound. AP4 pauses 60 s on the runtime's timer (monotonic under Tokio, simulated under the deterministic runtime), with `m1_committee_clock_jump`. A storage note splits G1's refusal. |
| 3 | High | The channel caps do not match the transport | **Fixed.** Confirmed: one message limit, queues of `max_peers` × burst (`channels.rs:207-236`), and waiting on rate (`connection.rs:220-235`). The table now gives frame limits checked on receipt (backfill from marshal's limits) and per-peer rates at burst 1. C2 bounds queued input at 8 × `max_peers` × `MAX_MESSAGE`, within 320 MiB. A note moves storage P2's backlog and 128-byte check to match. |
| 4 | High | The genesis parent commitment fails codec validation; genesis limits and first start are unspecified | **Fixed.** The genesis context uses the simulation's valid commitment (`genesis_parent`, one minimum and one extra shard). Genesis is capped at 512 accounts to fit G1's state-change bound, with L = 2⁶³ and no transactions. D2 orders first start and resumes after a crash at each step. |
| 5 | Medium | Embedded-context equality is tautological on recovery; AP3 names `finalize` for missed blocks | **Fixed in part.** AP3 routes missed blocks to `Store::deliver` and acknowledges only after success. On the embedded path the application sees only the block's own context; the spec now cites Commonware's argument (`marshaled.rs:521-525`) that a notarization's f + 1 honest voters checked it live. `verify_verdicts` covers a wrong round and a wrong parent view on the live path. |
| 6 | Medium | V2's lookup lacks parent links and missing-entry cases; b at X and sync ordering are open | **Fixed.** The lookup holds parent digests; an uncertified parent is pending; a missing retained ancestor is corruption. Decision 0033 defines b at X under RT0's hour. State sync moves to PR 7, with `m1_state_sync`, after the consensus channels are bounded in PR 6. |
| 7 | Medium | Typed CW context pulls runtime and storage into the protocol crate; the tip receipt's zero sender | **Fixed.** The protocol crate keeps the context as opaque bounded bytes; `kestrel-consensus` decodes it and requires a canonical re-encoding. `tx_type` 0x0000 is reserved; a wallet-trust note says H5 credits only the recipient. |
| 8 | Medium | O-N1's options | **Fixed.** (c) names the stream and cryptography crates. (d), an upgrader with an approved, vetted hybrid implementation, is listed as an S3 scope change of unverified feasibility. |
| — | Notes and simplify | T2's admission view, nonce arithmetic, T3's per-peer share; the spacing claim; the security claim; the 3,950-byte workload | **Applied.** |

## Round 3 (commit 1e359f9), verbatim

## Verdict: Reject

The proposer’s normal path now reaches G1 before returning its block. The main blockers are WAL exhaustion without a recovery path, certification recovery that leaves round binding implicit, and first-start recovery that can confuse lost signer state with fresh provisioning.

The byte arithmetic checks out: **2,662 bytes** per transfer, **4,040** with first-send keys, and **1,379** per key record. **`MAX_TXS` is 392** with the embedded context. Even with the shortest non-genesis context, 393 transfers require 1,049,474 bytes. **393** is the receipt cap including tips. A plain transfer costs **2,762,000 base units (0.002762 KSTL)** before tips or account creation. The creation fee is **10.86×** that cost.

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Execution AP1–AP3, storage G1 | Timed-out views can fill the WAL without advancing height. Once full, new proposals and certifications wait for the commit they are needed to produce. A pending request can also block delivery if it waits inside the single Store task. | AP1 persists before notarization. Storage caps speculation at 32 blocks. `store/disk.rs:243–267` counts entries by height and prunes below a height. | Define crash-safe reclamation based on consensus’s safe retirement boundary. Keep dependency and capacity waits outside the Store task. |
| High | Execution BV1/AP2, protocol P4 | Embedded-context equality becomes a self-check during recovery. The contract also needs to distinguish exact coded bytes from a header digest shared by different valid signature encodings. | Coded `marshaled.rs:516–602` passes the embedded context and has an inferred re-proposal shortcut. `validation.rs:60–67,103–108` checks the commitment’s context hash. Current `Store::write` deduplicates by height and header digest. | Bind certification to the actual round and certified parent, enforce the header’s context hash, disable the shortcut in M1, and require G1 durability for the exact candidate commitment. |
| High | Network D2, signer K1, storage Q1 | “First step not done” has no durable discriminator. A crash inside `Store::create` can leave a directory that neither opens nor accepts creation. A lost signer record can look like permission to provision the same key again. | `store/recover.rs:50–95` writes the configuration ID last and refuses nonfresh state. K1 defines missing-record, retirement and journal checks. | Stage bootstrap durably and mark provisioning complete before engine start. Apply K1 on every subsequent start. Test crashes inside steps and missing records after voting. |
| Medium | Execution BV2/AP4/BP1 | The pause does not cover shard-only notarization or an already-ready finalize gate. A committee-wide backward step can still leave BP1 waiting past the pause for the parent’s timestamp. | Consensus B1, coded `marshaled.rs:835–856`, execution BP1. The named jump test covers only a forward step. | Define which votes the pause gates at release and when voting can safely resume. Keep G4/G5 clock-free and retain O-C6’s idle heartbeat. |
| Medium | Network C1–C2/T6 | The resolver cap omits its response framing. The mailbox formula applies to authenticated transport with one tracked set, while the simulation’s inbox and channel mailboxes are unbounded. | Vendored `simplex/limits.rs:14–20`; pinned p2p `lookup/network.rs:77–96`, `simulated/network.rs:1414–1443`. | Use the framed resolver limit, pin one tracked set, and enforce and test bounded ingress in the simulation. Pin the proof per-peer rate and preserve P2’s 200/s aggregate. |
| Medium | Execution V2, network C1, 0033 PRs 6–7 | Sync still has a bootstrap gap. Y5 needs `b` at `begin`, while discovering it via backfill can require a header below the serving floor. The 1 MiB row also leaves sync framing, queue and deadline open. | Storage R3/Y3/Y5.2/Y6. AP3 branches between `finalize` and `deliver`, although only G5 specifies repeat acknowledgement. | Specify a bounded authenticated floor-discovery step and how marshal starts at X. Use G5 for every delivery. Set sync limits before PR7 and split proof serving from state sync. |
| Medium | Protocol genesis/P2/P5, network D3 | The synthetic genesis **parent** now decodes, but the actual genesis coding commitment is still unspecified. D3 always invokes init and gives no way to select the directory for a restart. | `sim/src/coded/node.rs:49–64` separately constructs the precomputed genesis commitment. D1 publishes by rename. | Pin that commitment in the genesis vector, test the first child and maximum genesis, and give the script an explicit existing-directory path. |

The earlier fixes hold for live leader binding, opaque context in the protocol crate, message-only IDs, first-send key ownership, nonce replay protection, tip accounting and H5, and the kind-1 WAL layout. Supply decreases by the burned fees. T2–T5 now bound the named queues and caches. Specify when an envelope enters the cache so a full verification queue cannot suppress a valid retry.

**O-N1 is real.** The pinned SAKE exchange is X25519-only and V8 fails closed. Waiting for S3 preserves both hard rules. Option (b) requires changing both. Backporting and using a vetted implementation through `Upgrader` both bring S3 work into scope. Their feasibility and the nine future PRs’ independent buildability are **unverified**.

## Missing tests

- Heal after enough nullified views to fill the WAL, including a restart and delivery while verification waits.
- Recover a certification with a wrong round or parent view, and require exact durable bytes for two commitments sharing a header digest.
- Jump all clocks backward with ready vote gates, then verify safe recovery.
- Deliver a full resolver reply and saturate simulated ingress, then retry a transaction dropped at capacity.
- Sync at the exact pruned floor and restart after commit but before marshal acknowledgement.

## Anything to simplify

- Keep one authoritative retention rule and one G5 delivery path. Trim changelog entries that duplicate the review log.
## Round 3 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Timed-out views can fill the WAL, halting the chain | **Owner decision: execution spec O-E3.** Confirmed: G1's bound is 32 blocks above the committed height, the WAL is pruned only by height (`store/disk.rs:243-267`), and every verified proposal is certified. Fixing it changes the approved storage spec. Recommended (a): at most 4 entries per height and 32 heights, replacing a height's oldest non-ancestor entry, which is safe because B3 needs durability only at the finalize vote and G5 brings a replaced block back without the bound. Alternative (b) needs a Commonware patch. AP3 now keeps every wait outside the single `Store` task. PR 2 waits on O-E3. |
| 2 | High | Embedded-context equality is a self-check on recovery; one header digest can name two block bodies | **Fixed in part.** `tx_root` now hashes each transaction's exact bytes (protocol P4), so one header digest names one body. `Store`'s deduplication by header digest is therefore exact, while IDs still hash M. The re-proposal shortcut applies only at an epoch boundary, and M1 has none. Binding recovery to the certified round would need a Commonware patch, since the application sees only the embedded context there. The spec relies on Commonware's argument (`marshaled.rs:521-525`) and says so. |
| 3 | High | First start has no durable discriminator; a lost signer record looks like fresh provisioning | **Fixed.** D2 splits provisioning from starting. Provisioning wipes partial state and redoes it, which is safe because nothing has voted, then writes a `provisioned` record. Every later start applies K1, so a lost record retires the key. Tests cover a crash inside and between steps, and a record lost after voting. |
| 4 | Medium | The pause's scope; a committee-wide backward step | **Fixed.** AP4 says the pause gates what BV2 gates, and that a backward step on every node waits for clocks to pass the last block's time, since block time never goes back. The scenario covers both directions. |
| 5 | Medium | Resolver framing; one tracked set; unbounded simulated queues; the proof rate | **Fixed.** The resolver limit includes its framing, and the node tracks a single set. C2's memory bound is proved on real transport in `devnet_smoke`; the simulation proves liveness only, as its queues are unbounded. Proofs get 16/s per peer plus P2's 200/s across peers. The envelope cache is filled only on entering the verification queue. |
| 6 | Medium | Sync bootstrap gap; one delivery path; sync limits; split proofs from sync | **Fixed.** Retention is by height: 72,000 kept, and a syncing node's b at X is X.height − 12,000, inside every serving peer's floor. Every finalized block goes through `Store::deliver`. C3 sets sync serving's queue and deadline. State sync gets its own PR 8 (ten PRs). |
| 7 | Medium | The genesis coding commitment; the devnet restart directory | **Fixed.** The genesis commitment follows the simulation's precomputation (`sim/src/coded/node.rs:48-64`), pinned in the vector with a first child and a 512-account genesis. `devnet.sh n dir` initializes only a new `dir`. |
| — | Simplify | One retention rule, one delivery path, shorter changelogs | **Applied.** |

## Round 4 (commit 1c0a496), verbatim

## Verdict: Reject

The normal proposer path now reaches G1 before returning, but O-E3’s proposed WAL eviction can break durability at finalize release or leave an unreplayable WAL. D2 can also mistake a lost provisioning marker for permission to reuse a consensus key.

**Arithmetic:** A transfer is **2,662 bytes**, or **4,040** with first-send keys. A key record is **1,379 bytes**. `MAX_TXS` is **392** with the embedded context and framing. Even the shortest non-genesis context makes 393 transfers take 1,049,474 bytes. **393 is the receipt cap**, including the tip receipt. The plain fee is **2,762,000 base units (0.002762 KSTL)**, and the creation fee is **10.86×** that.

## Findings

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Execution AP1–AP3, O-E3; storage G1/G4 | Per-height replacement can evict a block after certification succeeds but before its finalize vote leaves, or evict a parent of a retained descendant. G5 cannot repair either guarantee retroactively. The 32-height and byte bounds also need a progress argument. | `simplex/actors/voter/actor.rs:730` journals the vote after readiness. G4 treats missing WAL parents as corruption. | Require a crash-safe retirement boundary that protects pending vote releases and retained ancestry. Specify the byte and replay bounds together and keep PR2 gated on the decision. |
| High | Network D2; signer K1/K3 | A missing `provisioned` record authorizes wiping stores and reprovisioning with the configured key. Marker loss after voting can therefore bypass K1. K1 also runs without voting when both signer fields are absent. | D2 branches on marker absence alone. `Store::create` writes the configuration ID last. | Restrict destructive retries to an unpublished init staging directory. Starting an installed directory with missing or damaged metadata must fail closed. |
| High | Network C1–C2; 0033 PRs 6–7 | The simulation path still accepts peer input into unbounded queues. Post-dequeue checks and the real-transport test do not enforce the hard bound there. | Pinned `simulated/network.rs:1414–1443` uses unbounded inbox and channel queues. Authenticated transport’s mailbox bound applies to a different path. | Bound simulated ingress before enqueue in PR6 and test saturation there. Scope the 320 MiB claim to channel payloads and measure process memory separately. |
| Medium | Protocol P4; execution BV1/AP2 | The exact-body claim needs an explicit check of the **header’s** `context_digest`. Embedded-context equality during recovery is a self-check. | `validation.rs:103–108` checks the **coding commitment’s** context hash. `marshaled.rs:516–602` passes the embedded context back to the app. Live notarization already binds the real context at the commitment layer. | Require P4’s header-context check in every execution path. State the live notarization invariant recovery relies on and test it end to end. |
| Medium | Execution BV2/AP4/BP1 | The draft’s pause still permits shard-only notarization and already-ready finalize votes, contrary to the design’s stop-voting rule. The watcher also mistakes a late timer wake for a forward clock step. | Consensus B1, coded `marshaled.rs:835–860`, and pinned Tokio `Clock::current`/`sleep`. | Gate vote release during abstention and compare clock movement with actual monotonic elapsed time. Keep execution and G4/G5 clock-free and carry O-C6’s idle heartbeat into BP1. |
| Medium | Network C3; storage Y3–Y6; 0033 PR8 | The sync bootstrap is incomplete. `X − 12,000` needs a genesis clamp and an eligible serving peer. Frames, batch sizing and marshal’s restart anchor are underspecified. | A Y1 batch can contain 1,024 × 4,166 bytes before proofs, above C1’s 1 MiB reply cap. `marshal/core/mailbox.rs:1033–1045` defines `set_floor` and its prerequisites. | Specify target and peer selection, a saturating floor, bounded per-kind requests and batches, and installation of X’s verified marshal anchor before voting. Align STATUS and R3. |
| Low | Network T2–T5; 0033 PRs 4, 6–7 | The per-sender cap leaves its counted set ambiguous. The byte-cap proof is unreachable through M1’s pool, and PR7’s “every channel” flood includes sync before PR8. | 10,000 × 4,040 bytes is below 64 MiB. C1 names eight channels. | Define which entries count and when a queued transaction gets rechecked. Stage the flood test by channel availability. |

The earlier fixes hold for live leader selection through O-C6, message-only IDs, first-send ownership, nonce replay protection, ancestor-relative expiry, tip receipts and H5 reconciliation, the kind-1 WAL layout, genesis commitments, and the restart-directory argument. With checked arithmetic, supply falls by burned fees alone. G5 handles a crash after commit and before acknowledgement. The future PRs’ independent buildability is **unverified**.

**O-N1 is real.** Pinned SAKE uses X25519 and V8’s identity verifier fails closed. The options cover waiting, changing both hard rules, and two ways to bring S3 into scope. With the hard rules fixed and S3 parked, keep PR9 and characterization gated. The backport and alternative upgrader’s feasibility is **unverified**.

## Missing tests

- Exhaust WAL capacity, heal, and crash during reclamation with a live descendant and a ready finalize vote.
- Lose the provisioning marker after voting and verify that startup cannot recreate the journal.
- Reject a mismatched header context digest and exercise wrong-round recovery against a real notarization.
- Exercise a late timer wake and a clock jump with ready notarize and finalize gates.
- Saturate simulated ingress, retry a transaction dropped at capacity, and sync a maximum-size reply at the serving floor.

## Anything to simplify

- Use one authoritative retention rule and distinguish the sync bootstrap floor from the steady-state retention floor.
- Derive the pool’s effective byte bound from the transfer cap or state that 64 MiB is a secondary ceiling.
## Round 4 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | O-E3's per-height replacement can evict an entry whose finalize vote is still pending, or a parent of a retained entry | **Accepted; O-E3 stays open for the owner, with no recommendation.** The recommendation is withdrawn. O-E3 now lists the four constraints any fix must meet and two candidate directions: reclaiming by consensus's retirement boundary, or a Commonware patch so that only notarized blocks are certified. PR 2 waits for it. |
| 2 | High | A lost `provisioned` record allows wiping and reprovisioning a used key | **Fixed.** Provisioning moves into `kestrel devnet init`'s staging directory, before the rename. `kestrel node start` never creates or removes anything: missing or damaged stores or metadata stop it, and K1 applies on every start. |
| 3 | High | The simulated network queues without bound | **Answered, scope stated.** The hard rule is about production input, which only arrives on the authenticated transport, and C2 bounds that path. Commonware's simulated network is a test harness. C2 now scopes the 320 MiB bound to channel payloads on the authenticated transport, and characterization measures process memory separately. Bounding the simulator's queues would mean patching Commonware's test network, which is a new mechanism. |
| 4 | Medium | The header's `context_digest` check; recovery's self-check | **Fixed in part.** BV1 checks `context_digest` on every path that executes a block. Recovery's reliance on the live notarization invariant is stated in AP2. An end-to-end wrong-round test against a real notarization belongs to PR 6's `verify_verdicts` and scenarios. |
| 5 | Medium | The pause lets notarize votes and ready finalize votes through; late timer wakes | **Answered and recorded as a design deviation.** Coded notarize votes attest shards, not time. AP4 narrows the design's "stops voting" to clock-judged votes, and decision 0033 records it; stopping every vote needs a Commonware patch. A wake more than 1 s late also pauses the node, which is accepted. It is listed for the owner. |
| 6 | Medium | Sync bootstrap: the genesis clamp, peer selection, batch sizing, marshal's anchor | **Fixed in the plan.** The bootstrap floor is max(0, X.height − 12,000), separate from steady retention. PR 8 covers target and peer selection, Y1 batches split to fit 1 MiB, and marshal's `set_floor` at X before voting. |
| 7 | Low | The per-sender cap's set; the unreachable byte cap; flood staging | **Applied.** The cap counts the pool plus the verification queue, and a transaction is rechecked when it leaves the queue. The count cap binds first in M1, so the byte-cap test lowers its cap. The flood scenario grows with the channels. |

## Where the review stands

Four rounds; the review stops here for the owner's decisions. Rounds 1–3 found Highs that were fixed in the specs. Round 4's Highs:
- **WAL bound (O-E3):** an owner decision, with no safe design yet.
- **Provisioning:** fixed.
- **Simulated queues:** answered, with the scope stated.

Before another round:
- the owner settles O-E3, which changes execution AP1–AP3 and storage G1;
- the owner settles O-N1 and the AP4 deviation.

## Round 5 (commit 30ce079, after the owner decisions and decision 0034), verbatim

## Verdict: Reject

The owner’s design meets the **Finalizing** hard rule and consensus **B3** in M1. The application executes and validates, coded marshal supplies the durable block before the finalize vote, and G2 syncs the WAL before publication. No Commonware patch is needed for that ordering. The blockers are restart redelivery, rebuilding evicted execution state, and the scope of 0034’s retention guarantees. [Marshal’s finalize gate](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:499) · [Proposer gate](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/application/gates.rs:224)

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Storage G4–G5, execution AP3 | G5 handles duplicates only at h and h−1. Marshal can dispatch several blocks and lose a batch of acknowledgements before its cursor syncs. After three commits, restart can redeliver h−2. | Marshal pipelines delivery and persists drained acknowledgements together. The coded harness allows four pending acknowledgements. [Dispatch](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:1930) · [Ack sync](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:578) · [Harness](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/coded/node.rs:216) | Pin M1 to one pending acknowledgement, or validate and acknowledge duplicates across the configured replay window. Make `Update::Block` the sole delivery path. |
| High | Execution V2, AP1–AP3, storage Q3/G1 | AP2 waits for a locally certified parent whose execution state may have been evicted or lost at restart. Simplex can restore certification from its journal without calling the app again. Even a cached immediate parent can have missing QMDB ancestor handles. | [AP2](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/execution.md:136) · [Certification replay](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1180) | Fetch ancestry outside the store task, rebuild missing layers for propose and verify, and hold all unapplied ancestor handles through merkleization. Recheck the branch against the current committed tip. |
| Medium | 0034 constraints 1–4 | Ordinary pruning uses the **previous** witnessed finalization and runs before the current cursor sync. The voter fences new finalize votes at its finalized view. View pruning can leave stale children without their parents. Ordinary pruning also leaves the height-indexed cache alone, so cache growth can outlast a stall. Candidates can be stored before validation, so the honest-vote argument does not cover all cache bytes. | [Pruning](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2658) · [Height pruning](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2740) · [Vote fence](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/simplex/actors/voter/state.rs:774) | State the guarantee for live ancestry and distinguish Kestrel WAL replay from marshal and vote-journal recovery. A whole-cache bound is unverified on the pin. Removing the WAL admission cap removes the old progress failure. |
| Medium | Storage G2, G4–G5, Limits | Before the next boundary record, marshal’s durable delivery permits discarding h+1 and redelivering it. After the record, G4 can finish h+1 from the WAL before acknowledging its duplicate. The spec leaves durable tail removal implicit and 0034’s 4 MiB omits the third entry. | [G2–G5](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:159) | Validate the tail and remove it durably before reappend. State 4 MiB of steady-state payload and 6 MiB during commit or recovery. Align G5’s invalid-block outcome with BV3’s halt. |
| Low | 0033 PR3, storage G4 tests, 0034 citations | PR3 still rebuilds V2’s index from the WAL. G4’s prose still names speculative replay tests. The vote-journal citation matches the vendored assertion, while upstream uses different line numbers. | [PR3](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0033-m1-scope.md:43) · [G4 tests](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:188) | Use archive plus marshal ancestry, synchronize the test lists, and label vendored line numbers. |

O-N1(a), AP4, the M3 fee revisit and O-E2/O-P1 deferrals, and both approvals with signer O1 open match 0033. The plan still uses the broader clock-pause wording. Local Alto snapshots support the application comparison. Alto’s exact commit and dependency version are **unverified**.

### Missing tests

- Crash after three commits before marshal’s acknowledgement cursor syncs.
- Crash during WAL-tail removal, then redeliver and verify exactly one entry.
- Restart with a journal-certified parent and an empty execution cache. Repeat with an evicted grandparent.
- Heal after more than 32 stalled views and check live ancestry and durability at finalize release.
## Round 5 responses

Codex confirms that decision 0034 meets the Finalizing hard rule and B3, with no Commonware patch.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Marshal can deliver again up to `max_pending_acks` blocks, but G5 accepted duplicates only at h and h − 1 | **Fixed.** Confirmed (`marshal/config.rs:41-46`, `125-128`; the sim uses 4). G5 step 1 and G4 step 6 accept a block in [h − `max_pending_acks`, h] whose digest is the committed one in the retained archive, and halt on any other. M1 sets 4. `Update::Block` is the only delivery path (AP3). Test `redelivery_across_the_ack_window`. |
| 2 | High | AP2 waited for a "locally certified" parent whose state may be evicted, lost, or restored by Simplex from its journal | **Fixed.** New AP5: `propose` and `verify` never assume a cached parent state. They fetch ancestry from marshal outside the `Store` task, and G1 executes the missing ancestors, holding every unapplied layer. AP2 is pending while ancestry is being fetched, and false for a branch that does not descend from the committed block. Scenario `m1_restart_with_empty_cache`. |
| 3 | Medium | 0034's constraints overstated pruning and cache bounds | **Fixed.** The guarantees are scoped to live ancestry. Pruning is behind the *previously* witnessed finalization, the voter's finalize fence is cited (`state.rs:774-778`), and the height-indexed cache is pruned only below a floor. Candidates are stored before validation, and a whole-cache bound is unverified. Kestrel WAL, marshal and vote-journal recovery are separated. |
| 4 | Medium | Tail removal implicit; WAL sizes; G5's invalid-block outcome | **Fixed.** G4 step 5 checks the h + 1 entry and syncs its removal before any append. WAL sizes are 4 MiB in steady state and 6 MiB during a commit or recovery. G5 halts on a finalized block that fails G1, matching BV3. |
| 5 | Low | PR 3 rebuilds from the WAL; stale G4 test names; vendored line numbers | **Applied.** |
