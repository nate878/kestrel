# M1 PR 2d1: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr2d1-codex-r1.md` and the later rounds.

## Round 1

Output, verbatim:

**Verdict: reject.** The store can certify and commit a state transition under rules other than those fixed by its genesis.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `ledger/validity.rs:25,89`, `store/commit.rs:375` | Chain rules can change without changing cache identity. | `Chain.params` is publicly writable. A block can certify with altered fees under the same chain ID, then commit from cache when delivered with the correct `Chain`. A separately constructed chain can also pass the chain-ID check against its own ID while extending another chain’s parent. | Make genesis-derived rules immutable and check the supplied chain ID against the store’s chain ID before using cached results or executing. |
| Medium | `ledger/validity.rs:74`, Protocol Block, G1 | Genesis accepts a second body under its committed digest. | The protocol requires empty context bytes. `bind` skips the context check at height zero, and both APIs can then succeed by committed digest. `validity_tests.rs:96` explicitly accepts nonempty context. The store never checks the coding commitment cited in the README. | Require empty genesis context before lookup. Preserve the zero header digest field and correct the README and STATUS. |
| Medium | `store/input.rs:81`, G5.2 | A gap with a readable header and malformed body becomes corruption. | Full decoding precedes the height gate. The gap test changes transactions that still decode, so it only tests binding order. | Read the bounded header first. Return `Reject::Height` for gaps, then decode and bind eligible blocks. |
| Medium | `store/commit.rs:174–184`, storage Limits | Real replay retains decoded bodies for the entire missing path. | Each bound ancestor stays boxed before execution starts. The reported 12.8 → 14.9 MB per near-cap layer is a held-heap measurement using executed fixtures. It excludes real decode and branch-switch peaks. The reported run is **unverified**. | Retain borrowed bytes after binding, decode one ancestor at a time for execution, and label the measurement’s scope. |

Above genesis, inputs bind before digest matching, including supplied ancestors. Every real execution uses the same BV1 gate and root checks, with V2 deferred. At `2a4fd93`, Simplex builds over `Scheme::participants()` and Scheduled passes `()`. `Schedule` matches both, and payout lookup preserves genesis record pairing. Ledger error mapping is sound. Handover and pruning retain the committed header. The node and CLI release graphs exclude `test-utils`, and the rewritten executed tests still exercise staging, cache, and recovery.

Execution uses integer arithmetic and ordered changes. `execution_is_deterministic` checks repeatability on one workload. Test execution is **unverified** because the filesystem blocked compilation.

**Missing tests**

- Reject altered genesis context and a wrong-chain child through the real store APIs.
- Distinguish a malformed-body gap from an eligible malformed block.
- Replay real ancestry with a tampered body or invalid context, then verify no WAL write.
- Deliver a real child after handover and pruning, with a nonzero tip credited to the expected genesis payout.
## Round 1 responses

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | High | Chain rules can change without changing the cache's identity | **Yes.** `Chain.params` was public. A cached result was reused under any rules, and rules from another genesis could execute on this store. | `Chain` is built only by `Chain::of` and never changed (private fields, `params()`). Its chain ID hashes the genesis body that all its rules come from, so one chain ID means one set of rules. `bind(chain, block)` refuses another chain's block before any lookup, so a cached or committed result is reused only under its own rules. `check` refuses a parent of another chain, so no other genesis's rules execute on this store. Test `another_chain_refused` (the cached block under the other rules; a block with the other chain's ID on this genesis; delivered, it halts). | **Added:** the parent's chain ID check. The store holding the rules from `open` would instead add store state, and an `Option` for D-3's stores without a genesis. **Moved:** the block's chain ID check, from `check` to `bind`. |
| 2 | Medium | Genesis accepts a second body under its digest | **Yes.** Protocol spec, Block: genesis carries no context bytes. | `bind` requires an empty context at height 0. The README no longer says genesis's context is bound by its coding commitment. Tests: `block_validity`'s genesis case and `genesis_context_must_be_empty`. | **Removed:** genesis's exemption from the context check. **Added:** an empty context at genesis, which the protocol spec already requires. |
| 3 | Medium | A gap with a malformed body becomes corruption | **Yes.** `deliver` decoded the whole block before its gap check. | `kestrel_protocol::block::Block::read_header` reads the bound, `header_len` and the header, with `decode`'s own checks (P6). `decode` now uses it too. Delivery reads the header, refuses a gap, then decodes and binds. Tests: `header_read_alone` (protocol) and `malformed_body_behind_a_gap_refused`. | None. |
| 4 | Medium | A real replay keeps decoded bodies for the whole missing path | **Yes.** Every ancestor was decoded and boxed during the walk. | A real input is now its borrowed bytes. The walk reads headers alone, and each ancestor is decoded and bound as it executes, one at a time. The PR labels the memory measurement's scope: executed fixtures, the held heap after certification, excluding decode and branch-switch peaks. Test `tampered_ancestry_refused` (another body or context under an ancestor's header: refused, nothing held or written). | **Moved:** the ancestors' binding, from the walk to execution. |

**Missing tests:**
- Altered genesis context and a wrong-chain child through the store: `genesis_context_must_be_empty`, `another_chain_refused`.
- A malformed-body gap against an eligible malformed block: `malformed_body_behind_a_gap_refused`.
- Tampered ancestry, with no WAL write: `tampered_ancestry_refused`.
- A real child after pruning, with a tip credited to the genesis payout: `tip_paid_after_prune`. After a handover: not added. A real handover needs a state sync from peers, which the sim wiring (PR 6) brings. The round confirms that a handover keeps the committed header in the archive.

## Round 2

Prompt: `m1-pr2d1-codex-r2.md`. Output, verbatim:

**Verdict: approve with fixes.** `Chain` is immutable, but its constructor still permits two rule sets with the same chain ID. I found no path for that case to alter fees or credit a different payout.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [validity.rs:36](crates/execution/src/ledger/validity.rs:36), [genesis.rs:192](crates/protocol/src/genesis.rs:192) | The chain ID can identify an incomplete payout map. | `Chain::of` checks committee admission and silently truncates the payout pairing with `zip`. The encoder writes payouts without their own count. I verified that 43 payouts with zero accounts can encode identically to two payouts with 32 accounts. A held block can therefore succeed under a same-ID `Chain` that would return `Payout` on fresh execution. | Require exactly one payout per member before constructing `Chain`. |
| Low | [commit.rs:175](crates/execution/src/store/commit.rs:175) | Replay refusal precedence changed. | A malformed ancestor with a readable, matching header and a missing predecessor now yields `MissingAncestry`. Round 1 returned the body error first. | Document and test that the header walk takes precedence. |
| Low | [input.rs:82](crates/execution/src/store/input.rs:82), [storage Limits](docs/spec/storage.md:108), [STATUS](docs/STATUS.md:601) | Delivery and memory documentation remain imprecise. | The delivery rustdoc obscures G5’s gap exception. The 14.9 MB figure measures held heap using executed fixtures and excludes real decoding and branch-switch peaks. STATUS also calls the genesis findings open in its opening summary and closed below. | State the gap exception, qualify the figure in both places, and reconcile STATUS. |

The genesis, gap, and replay fixes hold on inspection. Genesis requires empty context and its empty transaction root. Both header readers share the same parser. Replay follows parent references, binds each ancestor before using its body, and retains no borrowed bytes in the cache. Re-decoding the same immutable bytes preserves the verdict. The new tests cover these cases and direct wrong-chain refusal, but miss the same-ID constructor case.

At `2a4fd93`, Simplex builds from `Scheme::participants()` and Scheduled passes `()`. `Schedule` matches both. The node and CLI release dependency graphs exclude `test-utils`. Test execution and the reported heap measurement are **unverified**. The read-only filesystem blocked compilation.

**Missing tests**

- Reject an incomplete payout map whose encoding matches canonical genesis.
- Replay multiple ancestors with a malformed body and a missing predecessor. Assert refusal precedence and no cache or WAL changes.
- Deliver a real, tipped child after handover.

## Round 2 responses

No High.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | `Chain::of` must decode the genesis bytes so each member has exactly one payout | **Yes.** `Chain::of` took a `Genesis` value, whose fields are public and need not have passed P5. It zipped the members with `payouts`, so a short list left a member with no payout (its blocks refused as `Payout`, which the code says is never met), and it dropped a key that did not decode instead of refusing it. | `Chain::of(genesis_bytes)` decodes the body (P5 reads exactly one payout per member) and takes the members' keys from `genesis::members`, the same decoding `admit` uses, which refuses an undecodable key. Test `chain_of_decodes_genesis_bytes` (a body missing one payout is refused). | **Removed:** `Chain::of`'s own key decoding and its silent drop. **Moved:** `admit`'s member decoding into `genesis::members`, shared with `Chain::of`. |
| 2 | Low | Replay's refusal order changed | **Yes:** the walk reads every ancestor's header before any executes, so a tampered ancestor above a missing one is refused as missing. | Kept: the walk by headers is what keeps bodies unread until they execute (round 1, #4). `ancestors`'s doc states the order, and `tampered_ancestry_refused` now pins it: a tampered height-2 ancestor with height 1 missing is `MissingAncestry { from: 1 }`, with nothing held or written. | None. |
| 3 | Low | Delivery and memory docs imprecise | **Yes.** | `deliver`'s doc states G5's gap refusal, from the header alone. STATUS qualifies 14.9 MB (held heap on executed fixtures, without decoding or a branch switch's peak) and its opening now says the 2c1 genesis findings are closed in 2d1. | None. |

**Missing tests:**
- An incomplete payout map whose encoding matches the canonical genesis: a `Chain` can no longer be built from a `Genesis` value, only from bytes; `chain_of_decodes_genesis_bytes` refuses a body short of one payout.
- Several ancestors with a malformed body and a missing predecessor: added to `tampered_ancestry_refused`.
- A real tipped child after a handover: not added, as in round 1 (PR 6 wires state sync).

## Round 3 (last of 3)

Prompt: `m1-pr2d1-codex-r3.md`, at commit 525c87e. Output, verbatim:

**Verdict: approve with fixes.** The remaining findings are documentation mismatches. I found no blocker in the real certification or delivery paths.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [Storage G1](docs/spec/storage.md:158) | G1 puts all block limits before execution. | The wire bounds are checked before execution. Executed changes, receipts, and WAL entry size are checked after execution and before staging. [Execution path](crates/execution/src/store/input.rs:120) · [Stage](crates/execution/src/store/commit.rs:256) | State when each set of limits is checked. |
| Low | [Storage Limits](docs/spec/storage.md:108), [STATUS](docs/STATUS.md:601) | The 14.9 MB figure lacks its measurement scope. Storage also cites the ordinary-block test for the near-cap figure. | The near-cap benchmark is `rebuild_memory_full_blocks`. It measures held heap after `certify_executed` on fixtures, excluding real decode and branch-switch peaks. [Benchmark](crates/execution/src/store/rebuild_memory_tests.rs:92) | Name the benchmark and label the figure as held heap for executed fixtures in both docs. |
| Low | [Execution README](crates/execution/README.md:60), [Delivery API](crates/execution/src/store/input.rs:82) | The README implies delivery returns `Reject::Block` for an unreadable header, and the API comment obscures the gap exception. | Delivery wraps header errors in `Error::Corrupt`. A gap with a readable, bounded header returns `Reject::Height` before body decoding. [Delivery gate](crates/execution/src/store/commit.rs:349) | Document the two outcomes explicitly. |

**Verified.** `Chain::of` is the sole constructor. Accepted genesis bytes round-trip exactly, so `Params::of` hashes the original bytes. P5 supplies one payout slot per member, shared key decoding preserves record order, and admission requires strictly ascending keys. The pinned `RoundRobin` selects from that same committee in Scheme order, so `BlockReject::Payout` is unreachable once `Chain::of` succeeds. `chain_of_decodes_genesis_bytes` proves the missing-payout rejection for its fixture.

The round 1 fixes hold. Candidates bind before digest lookup, genesis requires empty context, gaps short-circuit body decoding, and missing ancestors bind individually before execution. Fresh real blocks pass BV1 and the in-scope ledger checks before G1 validates the staged roots. Failed finalized validation becomes corruption. Both supported per-package release graphs exclude `test-utils`.

**Missing tests**

- Assert the chain ID equals the hash of the exact genesis input and check payout pairing over one full leader rotation.
- Deliver a real tipped child after a real state-sync handover.

**Unverified.** Test execution and Clippy in the read-only workspace, and the reported benchmark value. Nextest stopped before compilation because it could not write the target directory.

## Round 3 responses

No High and no Medium. The round budget is spent: no further round.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Low | G1 puts all block limits before execution | **Yes:** the wire bounds come before execution, the executed form's bounds after it, before staging. | Storage G1 and `run`'s doc state both. | None: wording made exact. |
| 2 | Low | The 14.9 MB figure lacks its scope and benchmark | **Yes.** | Storage Limits and STATUS name `rebuild_memory_full_blocks` and call it the heap held after certification, on executed fixtures, without decoding or a branch switch's peak. | None. |
| 3 | Low | README and `deliver`'s doc on delivery's outcomes | **Yes.** `deliver`'s doc was fixed in 8db390b (round 2's Low), after this round's commit. | The README states the three outcomes: `Reject::Block` for a certified block or ancestor, corruption for a delivered block whose header cannot be read, `Reject::Height` for a gap before the body is read. | None. |

**Missing tests:**
- The chain ID as the hash of the exact input, and payout pairing over a full rotation: added to `chain_of_decodes_genesis_bytes`.
- A real tipped child after a handover: not added (PR 6 wires state sync).
