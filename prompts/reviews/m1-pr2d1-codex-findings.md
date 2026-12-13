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

Prompt: `m1-pr2d1-codex-r2.md`. Verdict: approve with fixes. The verbatim output was not saved before the session hit its usage limit; the owner relayed its Medium, below. Round 3 rechecks the whole diff.

## Round 2 responses

No High.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | `Chain::of` must decode the genesis bytes so each member has exactly one payout | **Yes.** `Chain::of` took a `Genesis` value, whose fields are public and need not have passed P5. It zipped the members with `payouts`, so a short list left a member with no payout (its blocks refused as `Payout`, which the code says is never met), and it dropped a key that did not decode instead of refusing it. | `Chain::of(genesis_bytes)` decodes the body (P5 reads exactly one payout per member) and takes the members' keys from `genesis::members`, the same decoding `admit` uses, which refuses an undecodable key. Test `chain_of_decodes_genesis_bytes` (a body missing one payout is refused). | **Removed:** `Chain::of`'s own key decoding and its silent drop. **Moved:** `admit`'s member decoding into `genesis::members`, shared with `Chain::of`. |
