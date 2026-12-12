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

## Round 6 (commit 10bad04), verbatim

## Verdict — Reject

The owner’s WAL design satisfies the publication ordering in **Finalizing**. G1 executes and validates, coded marshal waits for a durable copy on both proposer and verifier paths, and G2 syncs the WAL before publishing. The initial durability gate needs no Commonware patch. **B3 also checks durability at vote release**, and 0034 has yet to establish that marshal’s pruning cannot race that release. [Verifier gate](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/coding/marshaled.rs:499) · [Proposer gate](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/application/gates.rs:224)

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | 0034 constraints 1–2, B3 | The pruning argument assumes marshal’s witnessed round is covered by the voter’s local finalized view. Marshal can process resolver-delivered finalizations independently. The voter checks its own floor before constructing the vote, then awaits journal sync before release. The spec gives no ordering that protects a stale candidate across that interval. A failing interleaving in M1 is **unverified**. | [Resolver ingestion](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:1755) · [Prune](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2658) · [Vote fence](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/simplex/actors/voter/state.rs:774) | Specify and test the ordering with the actual M1 wiring. Whether it needs a Commonware patch is **unverified**. Scope ancestry to the live branch and its finalized anchor. |
| High | G4.6, G5, AP3 | G4 still returns finalizations for a second delivery path, and STATUS feeds them to `Store::open`. That contradicts AP3’s sole `Update::Block` path. `Update::Tip` can precede durability, and gap repair can deliver a block without a standalone certificate at its height. | [G4](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:184) · [Marshal updates](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/mod.rs:256) · [Gap repair](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2144) | Recover locally in G4. Route all subsequent commits and duplicate checks through `Update::Block`. Remove the startup feed and update its tests. |
| Medium | V2, AP2/AP5 | AP5 adds the missing rebuild, but V2 still waits for local certification. Fetching outside the store also lets the committed tip move before execution. Missing data, a stale request and an invalid branch need distinct handling. | [V2](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/execution.md:72) · [AP5](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/execution.md:155) | Use AP5 throughout. Recheck against the current tip when the store takes the work, trim newly committed ancestors and keep unavailable ancestry pending. |
| Medium | 0034 constraints 3–4 | Kestrel’s 4/6 MiB limits bound WAL payload, and its replay redoes at most one commit. Whole-stack bytes and replay remain **unverified**. Rebuild depth also depends on local commit lag, even while the committee finalizes. The height-indexed cache can retain data after finality resumes. | [0034](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0034-unfinalized-blocks-in-marshal.md:37) · [Height pruning](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2740) | State those scopes explicitly. The progress argument removes the old WAL-cap deadlock. |
| Low | Plan, G4–G5 | The plan still requires WAL before the next height and describes hour-long retention in the WAL row. It also retains the broad clock pause. G4/G5 should use a genesis-safe acknowledgement window. | [Plan](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/design/kestrel-testnet-plan.md:284) · [Crash safety](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/design/kestrel-testnet-plan.md:300) | Align the plan with 0034 and AP4. Specify `h.saturating_sub(4)`. |

The four-entry window covers marshal’s batched acknowledgement replay under M1 retention. Before the new boundary record, checked tail removal can use pinned `Journal::init_at_most` after validation, then rely on redelivery. After the record, G4 completes the commit and G5 acknowledges the duplicate. G5’s invalid-block halt now matches BV3, and PR3’s WAL lookup and speculative replay tests were corrected.

I checked 0034’s Commonware citations against the vendor and pin. Local Alto snapshots support the behavioral comparison. Alto’s exact commit and dependency version are **unverified**. O-N1(a), AP4, the M3 fee revisit and O-E2/O-P1 deferrals, and both approvals with O1 open match 0033.

## Missing tests

- Pause finalize release during journal sync while marshal independently catches up and prunes.
- Advance the committed tip during ancestry fetch, on the same branch and on a sibling.
- Restart with repaired blocks lacking per-height certificates and deliver them only through `Update::Block`.
## Round 6 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Marshal's pruning could race a finalize vote's release | **Answered with an argument and a test.** Decision 0034 gains "Pruning and the finalize vote's release". Marshal prunes only after it has processed a finalization's height (`actor.rs:2658-2660`), and dispatches only archived blocks (`actor.rs:584-586`). So any block pruning removes is either finalized, archived and committed, or below a finalized view and off the finalized chain, which Simplex's safety says can never finalize. Neither breaks B3, which is about a finalization's signers. Sim scenario `finalize_release_during_marshal_prune` checks it. If B3's per-release harness check fires on a never-finalizable block, it goes to the owner before B3's test changes. No Commonware patch. |
| 2 | High | G4 still fed finalizations through a second delivery path | **Fixed.** G4 step 6 takes nothing from consensus. Every finalized block above h, and every duplicate in the acknowledgement window, arrives only through `Update::Block` and G5. STATUS item 7 and the tests are updated. |
| 3 | Medium | V2 still waited for local certification; the tip can move during the fetch | **Fixed.** V2 defers to AP5. When the `Store` task takes the work, it rechecks the branch against the current committed block: committed ancestors are skipped, a branch off the committed chain is false, and unavailable ancestry stays pending. Test `tip_moves_during_ancestry_fetch`. |
| 4 | Medium | The scopes of 0034's bytes and replay | **Fixed.** The 4/6 MiB is WAL payload. Whole-stack bytes and replay are Commonware's and unverified. Rebuild depth includes local commit lag, and the height-indexed cache can keep data after finality resumes. |
| 5 | Low | The design's WAL and clock lines; a genesis-safe window | **Applied.** The design's two crash-safety lines and its clock pause follow decisions 0033 and 0034. The window is [h.saturating_sub(`max_pending_acks`), h]. |

## Round 7 (commit fc997a9), verbatim

## Verdict — Reject

G1 and G2 preserve the WAL-before-publication rule. The remaining blocker is durable possession at **every finalize-vote release**, as B3 requires. Decision 0034’s new argument covers votes that contribute to a finalization. B3 also covers votes for blocks that never finalize.

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | 0034 constraint 1, G1, AP2, B3 | Marshal can prune independently of the voter. The voter checks its own finalized view before awaiting journal sync, then releases the staged vote. Also, a cache write below the prune floor can return a successful sync handle without storing the candidate. Excluding votes for losing forks from the test would weaken B3. The exact failing M1 interleaving and whether a Commonware patch is required are **unverified**. | [0034’s argument](docs/decisions/0034-unfinalized-blocks-in-marshal.md#pruning-and-the-finalize-votes-release), [B3](docs/spec/consensus.md#test-plan), [voter sync and release](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1484), [marshal’s pruned-write path](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:1315) | Keep the per-release check. Prove that the M1 wiring preserves the exact block through release or suppresses the release, including a write below the prune floor. Qualify the no-patch conclusion until then. |
| Medium | 0034 constraints 2–4, execution V2 | Live ancestry can use the finalized anchor and fetch missing blocks. A retained stale fork can still lose a parent, so the original ancestry constraint holds only for live branches. Kestrel’s 4/6 MiB payload bound and one-commit replay hold. Whole-stack bytes and replay remain **unverified**. The residual still equates transient depth with stall duration, although local commit lag also adds layers. V2 gives its unfinalized header index no eviction rule. | [0034’s four constraints](docs/decisions/0034-unfinalized-blocks-in-marshal.md#the-four-constraints-execution-spec-o-e3), [V2](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/execution.md:69) | State the live-ancestry scope and distinguish committee unfinalized depth from local rebuild depth. Tie V2’s speculative entries to the evictable cache or the active ancestry walk. Removing the WAL cap eliminates the original certification deadlock. |
| Medium | Execution AP2/AP5 | The tip recheck handles a same-branch advance that stops below the candidate. If the candidate itself commits while verification is in flight, the strict descendant rule can return `false` for an already committed canonical block, despite AP2 reserving `false` for permanent invalidity. | [AP2 and AP5](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/execution.md:136) | Define cancellation for an already committed canonical candidate. Keep `false` for a conflicting branch and pending for missing ancestry. |
| Low | Storage G5 and Limits, design invariants and restart | G5’s `BeforeWal` test still says G4 returns a finalized block. The Limits row still shows 403 receipts instead of M1’s 393. The design still requires a WAL write before the next height and a restart check against a per-height certificate, although marshal can deliver repaired blocks without one. | [G5](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:196), [protocol limits](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/protocol.md:154), [design invariant](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/design/kestrel-testnet-plan.md:367) | Update the test and Limits row, and align the design with G2, G4 and G5. |

The recovery sequence holds as specified. Before the boundary record, G4 validates and durably removes the tail, then marshal redelivers. After the record, G4 completes the commit from the WAL. G5 checks duplicates against the retained archive across the genesis-safe acknowledgement window. G4 and STATUS now use `Update::Block` as the sole delivery path.

I checked 0034’s citations against the vendored pin. The local Alto snapshots support the behavioral comparison. Alto’s exact revision and dependency version are **unverified**. D4 and O-N1(a), AP4’s narrowing, the M3 fee revisit and O-E2/O-P1 deferrals, and both approval marks with signer O1 open agree with 0033.

### Missing tests

- Pause vote release during journal sync while marshal prunes. Check every release, including a losing fork and a candidate write below the prune floor.
- Finish ancestry fetching after the candidate itself commits. Verify that the request never returns `false` for that canonical block.
## Round 7 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | B3 checks every finalize release, losing forks included; marshal's pruning, or a candidate written below its floor, could fall between the voter's check and the release | **Fixed, with no Commonware patch.** The node acknowledges a delivered block only after the voter has reported a finalization at or above the block's context round (execution AP3). Within an iteration, the voter publishes its finalize vote before it reports a finalization (`voter/actor.rs:1066-1073`). It builds none at or below its finalized view (`state.rs:774-778`). Marshal processes a height only on its acknowledgement and prunes only behind processed finalizations. So every pruned view, and every skipped-write floor (`actor.rs:1315-1320`), is below a view whose finalize votes have all been published. B3's per-release check is kept, and the scenario `finalize_release_during_marshal_prune` covers losing forks and below-floor writes. The liveness argument is in decision 0034. |
| 2 | Medium | Live-ancestry scope; committee depth versus local rebuild depth; V2's speculative entries | **Fixed.** Constraint 2 holds for live branches. The residual separates the committee's unfinalized depth from a node's rebuild depth, which adds its commit lag. V2's unfinalized entries are evicted with G1's cached states. |
| 3 | Medium | A candidate that commits during verification would answer false | **Fixed.** AP5 answers true for a candidate that is itself now committed, false for a conflicting branch, and pending for missing ancestry. Tested in `tip_moves_during_ancestry_fetch`. |
| 4 | Low | G5's `BeforeWal` text; the 403 receipts; the design's invariant 3 and restart line | **Applied.** The Limits row takes 393 receipts and 1,435 changes from the protocol spec. The design's invariant 3 now says a certified block is durable in marshal's cache before its finalize vote or the next height, and reaches the WAL before publication. This rewords a "never weakened" invariant to follow decision 0034, and it is flagged to the owner. |

## Round 8 (commit 7d1b8f5), verbatim

## Verdict · Reject

Round 8 closes the finalize-vote race on the ordinary delivery path. The voter syncs its journal, releases its staged finalize vote, then reports finalization. AP3 can use that report to release acknowledgements without letting ordinary pruning overtake a vote. State-sync floor installation bypasses that ordering, so B3 remains unproven across handover and restart. G1’s execution gate and G2’s WAL-before-publication ordering satisfy the corresponding parts of the Finalizing hard rule.

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | 0034 constraint 1, AP3, B3 | `SetFloor` can advance marshal’s processed height and prune before an acknowledgement. PR 8 orders this before voting but does not require Simplex to recover at or above the same floor after a crash. A configured voter floor is reported before its journal sync. A failing M1 release and the need for a patch are **unverified**. | [0033 PR 8](docs/decisions/0033-m1-scope.md#pull-requests-in-order), [marshal floor install](vendor/commonware-consensus/src/marshal/core/actor.rs#L1435), [voter startup](vendor/commonware-consensus/src/simplex/actors/voter/actor.rs#L1135) | Seed both actors from the same verified, recoverable handover certificate before enabling voting. Carry that ordering through restart and keep B3’s per-release check. |
| Medium | AP3, G5, 0033 PR 6 | Catch-up can exhaust the four delivery slots while the voter trails marshal. PR 6 puts G5 delivery before voting, while 0034 relies on the lagging voter running to release those slots. Genesis is also dispatched, but the voter emits no genesis finalization report. | [0033 PR 6](docs/decisions/0033-m1-scope.md#pull-requests-in-order), [dispatch window](vendor/commonware-consensus/src/marshal/core/actor.rs#L1934), [genesis voter floor](vendor/commonware-consensus/src/simplex/actors/voter/state.rs#L305) | Start voter recovery after G4, concurrently with G5. Keep acknowledgement waits outside the delivery and Store tasks. Treat the checked genesis anchor as round zero. |
| Medium | Execution BV2, AP2, AP4–AP5 | AP5’s unconditional `true` for a candidate committed during verification can bypass BV2 or the clock pause. G5 can commit that candidate without a clock check while the local voter still trails. | [BV2 and AP2–AP5](docs/spec/execution.md#block-validity-bv), [G5](docs/spec/storage.md#certification-commit-and-publication-g) | Reuse the committed execution result and still require AP2’s context and clock gates before returning `true`. |
| Medium | 0034 constraints 2–4 | Parent retention holds for live ancestry and its finalized anchor. A retained stale child can lose its parent. The WAL cap deadlock is gone, and 4/6 MiB and one-commit replay hold for Kestrel’s WAL. Active rebuilds and whole-stack bytes and replay lack an established bound. Stall duration alone does not describe depth when finality advances intermittently. | [0034 constraints](docs/decisions/0034-unfinalized-blocks-in-marshal.md#the-four-constraints-execution-spec-o-e3) | State the narrower ancestry guarantee and describe depth by the height gap beyond committee finality, plus local commit lag for rebuilds. Record whole-stack bounds as **unverified**. |
| Low | STATUS, storage O-S4, design | STATUS item 7 omits the voter condition. O-S4 still describes a certification-time WAL entry. The sync overview still requires a certificate at each height, although marshal can deliver repaired ancestors. | [STATUS](docs/STATUS.md#up-next), [O-S4](docs/spec/storage.md#open-questions), [design sync](docs/design/kestrel-testnet-plan.md#storage-and-pruning) | Reference AP3, mark the old O-S4 format superseded, and describe repair through certified ancestry. |

Before the boundary record, G4 checks and durably removes the WAL tail, then marshal redelivers. After the record, G4 completes the commit and G5 recognizes a matching duplicate from the retained archive. V2 now evicts its unfinalized index entries with their states. The corrected receipt limit and settled decisions agree across the specs, including O-N1(a), AP4, the M3 fee revisit and deferrals, and both approvals with signer O1 open.

I checked the Commonware citations against the vendored source and its pin metadata. Independent comparison with the published crate is **unverified**. Local Alto snapshots support the stateless-verification and acknowledgement comparison. Alto’s exact revision and dependency version are **unverified**.

### Missing tests

- Crash after marshal installs the sync floor and before Simplex syncs it, then restart and check B3 at every release.
- Catch up more than four blocks with marshal ahead of the voter and no new finalization, including genesis delivery.
- Commit an in-flight verification candidate through G5 during the clock pause and check that verification stays pending.
## Round 8 responses

Codex confirms that the acknowledgement ordering closes the finalize-vote race on the ordinary delivery path.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Marshal's state-sync floor bypasses the ordering, across handover and restart | **Fixed, with no Commonware patch.** At every start, after G4, the node starts Simplex with `Floor::Finalized` set to marshal's finalization of its committed block (`mailbox.rs:726`). Simplex applies and reports that floor before it replays or votes, and never rolls back below a journaled one (`voter/actor.rs:1135-1145`). Marshal's floor moves only at a handover, before Simplex first starts. Later starts pass a floor at or above it, so a crash between the two is covered by the next start. Scenario `m1_state_sync` crashes between the floor install and Simplex's sync. |
| 2 | Medium | Catch-up could exhaust the acknowledgement slots before the voter runs; genesis has no report | **Fixed.** The voter starts after G4, alongside G5, and its reported startup floor releases acknowledgements up to the committed block. Genesis counts as round zero. Waits stay outside the delivery and `Store` tasks. `m1_catch_up` covers more than four blocks behind with no new finalization, and genesis. |
| 3 | Medium | AP5's `true` for a committed candidate bypasses BV2 and the pause | **Fixed.** The committed result is reused, but `true` still waits for AP2's context check, BV2's window and AP4's pause. |
| 4 | Medium | 0034's scopes | **Fixed.** Ancestry holds down to the finalized anchor. Depth is the height gap beyond the last finalization, plus local commit lag for rebuilds. Active rebuilds and whole-stack bounds have no established bound. |
| 5 | Low | STATUS item 7, O-S4, the design's sync line | **Applied.** |

## Round 9 (commit 8e0cf4e), verbatim

## Verdict — Reject

AP3 can block startup after a valid G5 commit. Marshal may deliver a repaired block without a finalization certificate at that height, but AP3 requires that exact certificate before starting Simplex. This leaves decision 0034’s restart argument incomplete.

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Execution AP3, 0034 constraint 1, B3 | Crash after committing a repaired ancestor of a later certified block. G4 recovers that ancestor as the tip, but marshal’s exact-height lookup can return `None` from both the archive and cache. Simplex cannot start as specified, so the acknowledgement gate cannot unblock catch-up. | [AP3](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/execution.md:145), [Gap repair](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2440), [Lookup](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2090) | Start from a verified, recoverable certificate covering marshal’s pruning floor, allowing a certified descendant whose ancestry includes the committed tip. Keep state application in G5. |
| Medium | AP3, Y5, 0033 PR 8 | Handover lacks a durable ordering between making X openable and making its certificate available for startup. `set_floor` enqueues an asynchronous operation that can require fetching X’s full block. The new crash test starts after installation and misses this earlier gap. | [Y5](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:282), [PR 8](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0033-m1-scope.md:48), [Floor API](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/mailbox.rs:1031) | Make X’s verified certificate recoverable before handover becomes openable. Specify how startup resumes an interrupted marshal installation before voting. |
| Medium | AP5, 0034 constraint 4, network-input hard rule | The 32-entry cache caps retained states. AP5 separately holds one layer per fetched height during a rebuild, with no established resource bound. Channel limits do not bound this allocation. | [AP5](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/execution.md:156), [Hard rule](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/CLAUDE.md:32) | Specify bounded rebuild work and a catch-up path that preserves progress without restoring the certification refusal. |
| Medium | Storage Y3, STATUS 6a, design clock line | Y3 still calls for a certificate at every recent height, and STATUS assumes one at the published tip. Both can encounter repaired ancestors. The design also says the voter rejects on clock skew, while BV2 keeps verification pending. | [Y3](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:272), [STATUS](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:566), [Design](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/design/kestrel-testnet-plan.md:209) | Carry certified ancestry through sync and define proof serving at certificate-bearing committed heights. Use BV2’s pending verdict in the design. |

The ordinary acknowledgement ordering holds. The voter syncs and releases its finalize vote before reporting finalization. G1 plus marshal’s durability gate meets the execution and durability requirements at release on that path. G2 syncs the WAL before publication. Before the boundary record, G4 checks and removes the tail and G5 redelivers it. After the record, G4 completes the commit and G5 can acknowledge a matching duplicate within the four-slot window, subject to the startup blocker above.

Decision 0034 establishes parent recovery for live ancestry down to its finalized anchor, crash-safe Kestrel WAL reclamation, a 4/6 MiB WAL payload bound, and at most one commit replay. The old WAL-cap deadlock is gone. The unfinalized height gap and local commit lag describe rebuild depth. Whole-stack bounds and whether a Commonware patch is needed are **unverified**.

The genesis exception, concurrent catch-up, AP5 clock and context gates, and settled owner decisions agree across the specs, including both approvals with signer O1 open. I checked 0034 against the vendored source and pin metadata. Independent upstream comparison and Alto’s exact revision and dependency version are **unverified**.

## Missing tests

- Crash after committing a certificate-less repaired ancestor. Restart, verify B3 and drain the acknowledgement window without new finality.
- Crash after Y5 makes X openable but before marshal durably installs its floor. Restart from the same verified anchor.
- Rebuild deep ancestry with a lagging committed tip. Check peak memory and continued catch-up.
## Round 9 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | At restart, marshal may hold no certificate at the committed height (a repaired block) | **Fixed.** Simplex starts from the highest finalization marshal holds, searched down from its latest finalized block (`mailbox.rs:694-735`). That finalization is at or above the committed block, and covers a repaired block through its ancestry. If there is none above genesis, the node starts from genesis at height 0, and halts as corrupt otherwise. Scenario `m1_restart_after_repaired_commit`. |
| 2 | Medium | The handover has no durable ordering between X being openable and its certificate being available | **Fixed.** Y5 step 4's kind-1 entry carries X's verified finalization. A start whose marshal anchor is below X installs the floor again from that entry, and waits for marshal to report X processed before Simplex starts. `m1_state_sync` crashes before and after the install. |
| 3 | Medium | AP5's rebuild layers have no bound | **Fixed in part.** A node whose committed block is more than 64 heights below marshal's latest finalized block stays pending and catches up through G5 first. A rebuild is therefore bounded by the committee's unfinalized depth plus 64. That depth is decision 0034's residual. Bounding it would restore a certification refusal and its liveness risk, so it stays recorded as unbounded at the pin. |
| 4 | Medium | Y3 and STATUS 6a assumed a certificate at every height; the design's clock line | **Fixed.** Y3 accepts a block covered by a descendant's finalization, while X must carry its own. Proofs anchor at the highest committed block with its own finalization. The design says the voter leaves a proposal pending rather than rejecting it. |

## Round 10 (commit efe3590), verbatim

## Verdict — Reject

AP3 deadlocks at state-sync handover. The repaired-ancestor startup fix works on the ordinary G5 path, but AP5’s 64-height check does not establish the claimed rebuild bound.

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Execution AP3, storage Y5, 0034 constraint 1 | Installing floor X durably stores X and sets the processed cursor to **X−1**. Marshal then delivers X. AP3 waits for X to be processed before starting Simplex, while G5 waits for Simplex’s report before acknowledging X. Persisting X’s certificate before activation closes the earlier metadata gap, but a restart still needs the full block if installation never completed. | [AP3](docs/spec/execution.md#the-application-ap), [floor installation](vendor/commonware-consensus/src/marshal/core/actor.rs#L1423), [acknowledgement](vendor/commonware-consensus/src/marshal/core/actor.rs#L578) | Wait for the matching durable X anchor and a cursor at least X−1. Start Simplex at X or higher, then acknowledge X through G5. Specify recovery through a newer verified handover if peers can no longer supply X. |
| Medium | Execution AP5, 0034 constraint 4, network-input hard rule | The 64-height check compares the commit tip with **local marshal finality**. The claimed bound uses **committee finality** and omits the gap between them. The rule also leaves proposal rebuilds ungated and does not say when to stop an ancestry walk already under way. If the voter trails marshal, four unacknowledged deliveries can still stop G5 before it closes the gap. | [AP5](docs/spec/execution.md#the-application-ap), [unbounded ancestry stream](vendor/commonware-consensus/src/marshal/coding/marshaled.rs#L465), [dispatch window](vendor/commonware-consensus/src/marshal/core/actor.rs#L1934) | Apply a work limit before and during both rebuild paths. Specify how a lagging voter obtains an existing finalization and drains G5 without new finality. Establish progress for deep live branches before claiming a bound. |
| Medium | Storage P1/P4 and Y6, wallet-trust S2, STATUS 6a | At a repaired tip, STATUS selects an older certificate-bearing header, but storage still builds state proofs and sync offers at the current tip. The older certificate cannot authenticate those inputs. Y3 itself now correctly accepts certified ancestry and requires X’s own certificate. | [Proof inputs](docs/spec/storage.md#serving-proofs-p), [sync offers](docs/spec/storage.md#state-sync-y), [wallet S2](docs/spec/wallet-trust.md#state-proofs) | Require matching header, certificate and inputs. Defer replies that require the current tip’s certificate until a matching anchor is available. |
| Low | 0033 PR 6, execution format note, 0034, design invariant 3 | PR 6 still requires the committed block’s own certificate. Execution and 0034 still describe kind 1 as unchanged despite Y5 adding a finalization. The design still promises durability “before … the next height,” which the cited gate establishes only before finalize release. | [0033 PR 6](docs/decisions/0033-m1-scope.md#pull-requests-in-order), [execution notes](docs/spec/execution.md#notes-for-other-specs), [design invariants](docs/design/kestrel-testnet-plan.md#invariants-never-weakened) | Reference AP3’s startup rule, specify the kind-1 encoding and checks, and align the design with the actual durability gate. |

G1 plus marshal’s proposer and verifier gates satisfy **Finalizing** and **B3** on ordinary delivery. The voter releases its journaled vote before reporting finalization, so ordinary acknowledgement-driven pruning stays behind release. G2 syncs the WAL before publication. Before the boundary record, G4 checks and durably removes h+1 for redelivery. After the record, G4 completes the commit and G5 checks the duplicate against the archive before acknowledgement.

0034 preserves recoverable live ancestry. A stale retained child can lose its parent, so the original literal constraint is unmet. Kestrel’s WAL reclamation, 4/6 MiB payload limits and one-commit replay hold. The former WAL-cap deadlock is gone. Unfinalized depth is a height gap with no established pin-level bound, and whole-stack bytes and replay remain **unverified**. The handover fix uses existing APIs. Whether AP5’s remaining requirements need a Commonware patch is **unverified**.

I checked 0034’s Commonware citations against the vendor and the checksum-matched published pin. Local Alto snapshots support the behavior described. Alto’s exact revision and dependency version remain **unverified**. The clock narrowing, O-N1(a), M3 fee revisit and deferrals, and both approvals with signer O1 open agree.

### Missing tests

- Resume at X−1 with X durably installed and unacknowledged, then release X’s acknowledgement through the startup voter report.
- Restart an openable handover after peers prune X’s full block.
- Exercise deep rebuilds on both paths with stale marshal finality and a full acknowledgement window.
- Serve proofs and sync offers while the published tip is a repaired block without its own certificate.
## Round 10 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Handover deadlock: startup waited for X to be processed while X's acknowledgement waited for Simplex | **Fixed.** Startup waits only until marshal's anchor is X's durable block, with its processed cursor at X − 1 or above (`get_anchor`, `mailbox.rs:753`). Simplex then starts from a floor at or above X, and its startup report releases X's acknowledgement. If peers have pruned X's block before the install completes, the node stops and the operator syncs to a newer X. |
| 2 | Medium | The 64-height check does not bound a rebuild; proposal rebuilds and walks under way; a lagging voter | **Fixed, with the claim narrowed.** The check runs before a rebuild and at each fetched ancestor, on both `propose` and `verify`, and stops a walk under way. It caps how far commits trail marshal's known finality, not the rebuild. The gap to the committee's finality and its unfinalized depth stay decision 0034's residual. A lagging voter catches up through Simplex's own certificate paths; draining G5 behind it is marked unverified and tested (`m1_deep_rebuild`). |
| 3 | Medium | Proofs and sync offers at a repaired tip | **Fixed.** Y6, P1 and P4 answer replies that need the tip's finalization only at a committed block with its own; at a repaired tip they answer `busy` until one is published. |
| 4 | Low | PR 6's startup text; the kind-1 encoding; the design's invariant 3 | **Applied.** Kind 1 is X's header, receipts and verified finalization, checked at G4. Invariant 3 says the block is durable before its finalize vote is released. |

## Round 11 (commit 02392e1), verbatim

## Verdict — Reject

Round 10 removes the explicit wait for X’s acknowledgement, but AP3 can still deadlock after a successful floor install. Separately, G5 can commit a block whose covering certificate is unavailable on the next restart. [Execution AP3](docs/spec/execution.md#the-application-ap) · [Storage G5](docs/spec/storage.md#certification-commit-and-publication-g)

| Severity | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | AP3, Y5, 0034 constraint 1 | At cursor X−1, `get_anchor` returns **X−1** if marshal still stores the predecessor. AP3 waits for X and never starts the voter that would release X’s acknowledgement. An unconditional equality check also fails after the cursor advances beyond X. | [Floor install](vendor/commonware-consensus/src/marshal/core/actor.rs#L1423), [anchor semantics](vendor/commonware-consensus/src/marshal/core/floor.rs#L14), [vendored predecessor-retention test](vendor/commonware-consensus/src/marshal/mocks/harness.rs#L3974) | Check the durable cursor and X’s identity separately. At X−1, use marshal’s durable delivery of X as evidence before enabling G5 commits and acknowledgements. On later starts, accept a cursor beyond X after checking it against G4 and the startup certificate. |
| High | AP3, G5, G4 recovery | A torn marshal sync can preserve a resolver-delivered block and lose its certificate. On restart marshal can dispatch the surviving block. G5 commits it before the voter reports finality. A second crash then leaves AP3 with a committed tip above every locally available certificate, which it calls corruption. `Latest` reads the certificate archive, so searching down cannot find the missing proof. | [Resolver delivery](vendor/commonware-consensus/src/marshal/core/actor.rs#L1755), [split-sync recovery](vendor/commonware-consensus/src/marshal/core/actor.rs#L2144), [`Latest`](vendor/commonware-consensus/src/marshal/core/actor.rs#L2266) | Require recoverable finality evidence covering a delivery before G5 commits it. Fetch an existing certificate or certified descendant when needed, with a bounded recovery path. |
| Medium | AP3, Y5 | The fallback for pruned X has no trigger. `set_floor` enqueues the request and exposes no terminal “peers pruned X” result. Y5 also refuses to reuse the now-openable directory. | [`set_floor`](vendor/commonware-consensus/src/marshal/core/mailbox.rs#L1031), [floor fetch](vendor/commonware-consensus/src/marshal/core/actor.rs#L1295), [Y5](docs/spec/storage.md#state-sync-y) | Bound the startup wait and specify how to stage a newer verified handover in a fresh directory while preserving signer state. |
| Medium | AP5, 0034 constraint 4, Network input | The 64-height check now covers both paths and in-flight walks. It only measures local commit lag behind local marshal finality. Each walk can still accumulate an ancestry layer per height, and four outstanding acknowledgements can stall G5. Decision 0034 still claims the lagging voter can vote its way out. | [AP5](docs/spec/execution.md#the-application-ap), [dispatch window](vendor/commonware-consensus/src/marshal/core/actor.rs#L1924), [0034 liveness](docs/decisions/0034-unfinalized-blocks-in-marshal.md#pruning-and-the-finalize-votes-release) | Bound rebuild allocations and establish recovery with existing certificates when the window fills, without requiring new finality. |

On ordinary delivery, G1 plus marshal’s proposer and verifier gates satisfy **Finalizing** and **B3** at release. The voter publishes before reporting finalization, so acknowledgement-driven pruning follows release. G2 syncs the WAL before publication. Before the boundary record, G4 checks and durably removes h+1 for redelivery. After the record, G4 completes the commit and G5 checks any duplicate against the retained archive. [Storage G1–G5](docs/spec/storage.md#certification-commit-and-publication-g) · [Voter publication order](vendor/commonware-consensus/src/simplex/actors/voter/actor.rs#L1066)

0034 establishes live ancestry recovery and crash-safe Kestrel WAL reclamation, with 4/6 MiB of WAL payload and at most one commit replay. The literal parent-retention constraint fails for stale forks. The residual is a height gap that can persist across intermittent finalization. Whole-stack bytes, replay and catch-up progress remain **unverified**. Existing APIs support the handover fix. Whether the remaining recovery and resource requirements need a Commonware patch is **unverified**. I checked the Commonware citations against the vendor and checksum-matched published pin. Alto’s local snapshots support the behavioral comparison. Its exact revision and dependency version are **unverified**.

The repaired-tip `busy` behavior, PR 6 startup reference, kind-1 contents and design durability line are aligned. O-N1(a), AP4, the M3 fee revisit and deferrals, and both approvals with signer O1 open agree. 0033’s earlier “approval pending” sentence and “bounded index” wording still need alignment. [Decision 0033](docs/decisions/0033-m1-scope.md)

### Missing tests

- Install X with X−1 still archived, then restart before acknowledging X and again after the cursor advances beyond X.
- Preserve the resolver-delivered block but lose its certificate in a split sync, then crash again after redelivery and check startup.
- Exhaust the X fetch deadline and complete a newer handover with signer state preserved.
- Exercise both deep rebuild paths with stale marshal finality, a full acknowledgement window and no new finality.
## Round 11 responses

Both Highs are confirmed against the pinned source. They are left open for the owner's decision.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Handover start at cursor X − 1: `get_anchor` returns X − 1 while marshal still stores it | **Confirmed** (`marshal/core/floor.rs:14-40`: the anchor is the processed block when it is stored). Open: owner decision on the approach. |
| 2 | High | A torn marshal sync keeps a block without its finalization; G5 commits it, and a later start finds no certificate at or above the committed tip | **Confirmed.** Commonware documents this case itself (`marshal/core/actor.rs:2142-2145`: "an unclean shutdown during the concurrent sync of both archives can leave a block durable without its finalization"). Open: owner decision on the approach. |
| 3 | Medium | No trigger or fresh-directory path when peers have pruned X | Open, follows the decision. |
| 4 | Medium | Rebuild allocations and a full acknowledgement window behind a lagging voter | Open, follows the decision. |
| 5 | Low | Decision 0033's "approval pending" sentence and "bounded index" wording | Open, applied with the next fixes. |

Rounds 7–11 each found a High in the same place: marshal prunes on finalizations it learns of independently of the voter. Without a patch, Kestrel's only lever is to hold marshal's acknowledgements until the voter reports a finalization (execution AP3). That ties delivery and startup to the voter, and each fix adds a Kestrel rule. Marshal has no application hook to hold view pruning (`actor.rs:2650-2672`; `mailbox.rs:1050-1063` prunes finalized heights only).

## Round 11, resolved by the owner (2026-12-12)

The owner's process rules (root `CLAUDE.md`, PR #51) and reading of marshal: no Commonware patch. Marshal prunes a view only in `witness_round`, behind a previously witnessed round whose block is synced and processed, so a pruned view's block is durable in `finalized_blocks` or never finalizable. Verified at the pin. Two qualifications: installing a state-sync floor also prunes by height below X, and blocks there are already finalized and below the voter's floor; a check at each release would flag a pruned losing fork, so B3's harness checks at certification, as B3 states.

| # | Response |
| --- | --- |
| 1 | **Removed with the rule it broke.** The handover's anchor wait is gone. X's finalization in the kind-1 entry is marshal's `Start::Floor` and Simplex's floor (execution AP6), and marshal's durable progress supersedes it on later starts. |
| 2 | **Fixed by deletion.** Simplex starts from marshal's newest finalization, which marshal keeps at or below its processed height, so a torn sync leaves an older floor, not a halt (AP6). |
| 3 | Recorded as a residual in decision 0034 and tested in PR 8. |
| 4 | The acknowledgement hold is removed, so a lagging voter no longer blocks G5. AP5's 64-height limit stays. The rebuild residual stays in decision 0034. |
| 5 | **Applied** in decision 0033. |

Rules removed: the acknowledgement hold (AP3, G5), the startup floor search and its halt, the handover re-install and anchor wait, the pruned-X stop, G4's re-check of the kind-1 finalization (marshal verifies floors itself), Y6's older-anchor selection, and B3's per-release harness check. Rule added: AP6, one line replacing the startup rule; Simplex needs a floor, and marshal needs X's finalization to start after a handover. Words: specs −982, decisions −64, STATUS −51.

## Round 12 (commit 3febf8e), verbatim

**Verdict — Reject.** Removing the acknowledgement hold leaves a normal-path gap in B3 and the Finalizing hard rule. Marshal can prune a losing block while Simplex has its finalize vote staged for release. Checking durability at certification misses that interval.

| Severity | Path | Spec and rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|---|
| High | Normal path | B3, AP2, G1, Finalizing, 0034 | A running voter can stage a finalize vote, await journal sync while marshal independently processes later finalizations and prunes the losing block, then release the staged vote. The block’s inability to reach quorum does not prevent that release. A below-floor write can also return a successful handle without storing the candidate, so the handle alone cannot prove B3 even at certification. | [Voter’s local check](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/simplex/actors/voter/state.rs:774), [journal sync and release](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/simplex/actors/voter/actor.rs:1484), [marshal write paths](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:720) | Keep the release-time invariant. Have marshal retain the exact durable block through release, or suppress certification and release when that guarantee cannot be made. Keep the check out of `Store`. |
| Medium | Normal path | 0034, pruning argument | The disjunction is too strong. A canonical block can already have been finalized and removed from `finalized_blocks` by ordinary height pruning when its view is later pruned. The processed-height check establishes past durable delivery on the ordinary path. | [View pruning](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2650), [archive pruning](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:2713) | Qualify the statement by archive retention. Document that handover prunes below the dispatch floor at X−1. |
| Medium | Edge case (restart, state sync) | AP6, Y5, Corruption | Starting from the newest archived certificate or the verified X certificate is sound for valid inputs. Y5 drops the check that the recovered kind-1 certificate actually names X. Simplex verifies the certificate itself. Marshal can skip even that verification when its cutoff covers the supplied round. | [Simplex floor validation](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/simplex/config.rs:113), [marshal floor installation](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/vendor/commonware-consensus/src/marshal/core/actor.rs:1240) | Bind the recovered certificate to the handover header before using it as either floor. Define “newest” as the highest certificate in marshal’s height archive, which can be ahead of its processed cursor. |
| Low | Normal path | B3 evidence, 0033 PR 7, STATUS 6a/7, G5, Y6 | B3 and the simulation plan still require release-time checks. PR 7 points to item 6 instead of 6a. Item 6a leaves the terminal committee-record condition unclear. Item 7 and G5 say to acknowledge on return, where AP3 requires success. | [B3](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/consensus.md:341), [PR 7](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0033-m1-scope.md:47), [STATUS](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:566) | Align the evidence after fixing B3. Require the terminal record for replies that need it and acknowledge only successful delivery. |

I checked view and epoch eviction, handover height pruning, and ordinary finalized-archive pruning. Duplicate writes can share an existing sync. Prepared proposals defer their write, and the auxiliary height cache skips out-of-range epochs. None supplies the missing release guarantee. AP1/AP2 and BV2/AP4 retain the execution and clock gates. G5 still dispatches durable blocks in order, and G2/G3 sync the WAL before publication. The moved 0033 references match the pinned sources. The live interleaving and restart outcomes remain **unverified in simulation**.

**Missing tests**

- Pause a staged finalize vote across marshal pruning and assert durable possession at release or suppression, including a losing fork and a below-floor write.
- Restart after each split-sync outcome, including a certificate surviving without its block, and verify floor selection and delivery.
- Reopen a handover with a valid certificate for a different header and require a corruption halt.
## Round 12 responses

This is the last round: the specs' budget is spent, and round 11 found a High in the same area. Nothing is patched beyond the Lows.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High (normal path) | A finalize vote staged for release can go out after marshal prunes its losing block; a write below the prune floor returns a successful handle without storing | **Open, for the owner.** The release-time part contests the owner's choice to check B3 at certification (B3's own wording). The pruned block can never be finalized, so it is not a safety gap. The below-floor handle is a gap against B3's wording even at certification (`marshal/core/actor.rs:1315-1338`: `put_verified` is a no-op below the floor, and the handle reports success). |
| 2 | Medium (normal path) | "Durable in `finalized_blocks` or never finalizable" omits blocks finalized and then pruned by the archive's height retention | **Open.** Wording: such a block is already finalized, and so cannot be finalized again. Applied with the owner's answer to 1. |
| 3 | Medium (edge case) | Bind the kind-1 certificate to X's header before using it as a floor | **Open.** Restart edge case; the owner's rule 7 leaves it to PR 8's simulation (`m1_state_sync`). |
| 4 | Low | B3 evidence; PR 7's STATUS pointer; 6a's committee record; acknowledge on success | **Applied**, except the B3 evidence, which follows the answer to 1. |

## Round 12, resolved by the owner (2026-12-12)

| # | Response |
| --- | --- |
| 1 | **Patch 6 approved** (consensus D1): marshal's verify-stage write reports not durable when it stores nothing, so certification never succeeds for an unstored block. B3 stays checked at certification. If the simulation shows a liveness cost, the fallback is a recorded residual. |
| 2 | **Applied:** decision 0034 adds "or already finalized and pruned by height retention". |
| 3 | **Deferred, approved:** PR 8's `m1_state_sync` checks that a kind-1 finalization naming another header halts. |

No further spec rounds on #50 (over budget). Patch 6's code is reviewed in its own pull request, with a budget of three rounds.
