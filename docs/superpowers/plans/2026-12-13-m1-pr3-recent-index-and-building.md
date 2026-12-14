# M1 PR 3: the recent-block index and block building, Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** V2 reads its ancestors from memory, not from the archive. A leader builds a valid block from a slice of transactions (BP1–BP2), and builds it empty once its path above the committed block is longer than K = 256 (F6).

**Architecture:**
- **3a, the index:** the store keeps a small in-memory index of committed headers (digest, parent, timestamp). It is extended at each commit and rebuilt from the retained archive at `open`, which every restart and every handover's finish run. Unfinalized ancestors are already in memory: this call's executed blocks and G1's cache, which AP5 fills from marshal's ancestry. So V2's walk reads no disk, decodes no header and hashes nothing. D-5's archive walk is deleted.
- **3b, the builder:** `Store::build` orders the candidates (BP2) and runs them one at a time on the parent's state through an incremental form of the ledger's `execute`, skipping each one that fails. It takes the roots from the existing `Store::propose`, then certifies its own block with `Store::certify` and returns the bytes only if that passes (AP1; PR 6 requirement 3).
- **3c, the time and F6:** BP1's wait for the parent's time plus 50 ms is in `kestrel-node`, because the store and the ledger never read a clock. F6's rule is one branch in `Store::build` (new rule BP3).

**Tech Stack:** Rust 2024; Commonware 2026.11.0 (`commonware_runtime::Clock`, the deterministic runtime in tests). Kestrel crates: `kestrel-execution`, `kestrel-protocol`, `kestrel-node`.

**Spec:** `docs/spec/execution.md` V2 (Lookup), BP1, BP2, and the new BP3; `docs/spec/storage.md` R3 (`Kept::V2`) and G4; decision 0033 (PR 3), decision 0037 (F6, K); D-5 in the PR 2 plan; `docs/superpowers/plans/2026-12-13-m1-pr6-node.md` (requirement 3).

**Commonware first (process rule 1):** CW has no transaction builder and no header index Kestrel can use. Marshal keeps unfinalized blocks by digest and finalized blocks in its own archive, but Kestrel's store owns state and history (process rule 5), and AP5 already brings marshal's ancestry into the store. BP1 uses CW's `Clock::sleep_until` and `Clock::current`.

## Owner decisions (for approval with this plan)

- **D-1 (the index's window): 12,000 committed heights, not the last hour.**
  - **Why:** V2 never reads further. The lowest block the store can certify is the committed height plus one, and its walk reads ancestors down to 12,000 below it. R3 already keeps those 12,000 heights in the archive (`Kept::V2`), so the bound and the corruption rule stay the same.
  - **Cost:** 12,000 × 72 bytes, about 0.9 MB, and 12,000 archive reads at `open`. An hour at BV1's 50 ms spacing is 72,000 entries (5.2 MB) and 72,000 reads at every restart, for no reader.
  - **Spec:** V2's "Lookup from PR 3" says "the committed blocks of the last hour". This plan replaces it with the text below.
  - **Alternative:** keep an hour, as the spec says.
- **D-2 (F6's "locally known finalized height"): the store's committed height.**
  - **Why:** the memory F6 bounds is the path the store holds above its committed block. The committed height is never above marshal's latest finalized height, so the rule fires at least as early. AP5 already stops proposals while the two differ by more than 64. It needs no input from marshal, so PR 3 can test it alone.
  - **Alternative:** marshal's latest finalized height, passed in by PR 6's application.
- **D-3 (the leader's block is certified by its own store before it is returned): it executes twice.**
  - **Why:** AP1 and PR 6's requirement 3 say a leader proposes nothing its store refuses. Certifying the built bytes checks the builder against the same code every verifier runs.
  - **Cost:** the leader executes a near-cap block twice, about 33 ms more (decision 0037's timing).
  - **Alternative:** insert the builder's executed state into the cache directly. That saves the second execution but trusts the builder.

K = 256 is approved (owner, 2026-12-13: about 3.8 GB worst case, within the 16 GB target). Decision 0038 records it with D-1 to D-3 once approved, in 3a.

### Spec text this plan adds (lean style: one or two lines per rule, plus the test)

**V2, replacing "Lookup until PR 3", "Lookup from PR 3" and "Missing entries":**
> - **Lookup:** the walk follows parent links from the block's parent through the blocks this certification executes, then G1's cache, then the store's index of committed headers (digest, parent, `timestamp_ms`) for the 12,000 heights up to the committed one. The index is extended at commit and rebuilt from the retained archive at open (R3 keeps those heights). Unfinalized ancestry comes through AP5. A committed height the walk needs that the index lacks is corruption.
> - Proved by: the tests above, and `recent_index_rebuilt_at_open` and `index_rebuild_refuses_broken_links`.

**BP2, the tests line:** `builds_valid_blocks` (every built block passes BV1 and certifies, and invalid candidates are skipped), `order_by_tip_per_byte`, and `builder_stops_at_block_limits`.

**BP3 (new):**
> BP3. A leader builds its block empty when the block's height less the store's committed height exceeds K = 256 (F6; decision 0038). Validity is unchanged.
> - Proved by: unit test `empty_past_k` (heights K and K + 1 above the committed block).

## Global Constraints

- V2: `RECENT_MS` = 600,000; BV1's `SPACING_MS` = 50; `RECENT_HEIGHTS` = 12,000 (all in `ledger::validity`, never redefined).
- Blocks: `BLOCK_MAX` = 1,048,576 bytes, `MAX_TXS`, `CONTEXT_MAX` = 1,536, and the encoded length `2 + 281 + 2 + context + 4 + Σ(4 + tx_len)`, all from `kestrel_protocol::block`.
- F6: K = 256 (`store::EMPTY_PAST`).
- No clock in `store/` or `ledger/`: BP1's wait is in `kestrel-node`.
- `BTreeMap`, `BTreeSet` and `VecDeque` only; no hash-map iteration. No floating point: tip per byte is compared as `tip_a × len_b` against `tip_b × len_a` in `u128`.
- No `unwrap`, `expect` or `panic!` on any path from network or disk input. Corruption is `Error::Corrupt` with context.
- Files under about 500 lines. `store/commit.rs` (499) and `store/mod.rs` (512) take only one-line changes; new code goes in `store/recent.rs`, `store/build.rs` and `ledger/order.rs`.
- No G4 check of the archive floor against the window (owner, 2026-12-13, #69 round 2's Medium). The rebuild reads what the archive holds from `max(floor, h + 1 − 12,000)`, and a missing height is found where the walk needs it, as now.

## Review Focus

1. **A restart, and a handover that finishes at its exact floor** (`X − 12,000`): the index must hold every committed height a block on the new tip can name, genesis included on a young chain. Tests: `recent_index_rebuilt_at_open` and `index_covers_the_archive_after_handover` (3a).
2. **Candidates that fail:** a nonce gap, the same transaction twice, two transactions with one nonce, a bad signature, another chain's transaction, a `recent` outside the window or on a sibling branch, and an overspend. Each is skipped, the rest of its sender's transactions still get their turn, and the block certifies. Test: `builds_valid_blocks` (3b).
3. **The limits:** a pool larger than `MAX_TXS`, and one of first-send transactions (4,039 bytes each) that reaches `BLOCK_MAX` first. The builder stops, and the block encodes and certifies. Test: `builder_stops_at_block_limits` (3b).
4. **A parent the store does not hold, or one below the committed block:** `MissingAncestry`, with nothing built and nothing cached; the node then fetches the ancestry (AP5). Test: `builder_needs_a_held_parent` (3b).
5. **F6 at its edge, and after a restart:** paths of exactly K and K + 1 above the committed block. Then a restart, after which the path is rebuilt from ancestry and the rule still counts from the committed height. Test: `empty_past_k` (3c).

---

## PR 3a: the recent-block index (V2; replaces D-5's walk)

**Files:**
- Modify `crates/protocol/src/header.rs`: `Header` gains `timestamp_ms: u64`, read from the prefix. `read_prefix` already reads it.
- Modify `crates/execution/src/store/recent.rs`: add `Index`, and change `ancestor` to read the index instead of the archive.
- Modify `store/mod.rs`: add the field `recent: recent::Index` to `Store`.
- Modify `store/recover.rs`: `assemble` takes the index, and `open` builds it.
- Modify `store/commit.rs`: `commit` pushes the committed header.
- Tests: `store/recent_tests.rs`, plus a test in `store/handover_tests.rs`.
- Docs: the execution spec's V2 (text above), `docs/decisions/0038-m1-pr3-index-and-empty-blocks.md`, the `kestrel-execution` README, and STATUS.

**Interfaces:**
- **Produces:**
  - `recent::Link { digest: Digest, parent: Digest, timestamp_ms: u64 }`.
  - `recent::Index { first: u64, links: VecDeque<Link> }`, holding at most `RECENT_HEIGHTS` links, one per height from `first`.
  - `Index::rebuild(headers: impl Iterator<Item = Header>) -> Result<Index, Error>`: heights must rise by one and each parent must be the previous digest, or it is `Error::Corrupt`.
  - `Index::push(&mut self, header: &Header) -> Result<(), Error>`, with the same check, which drops the oldest link past `RECENT_HEIGHTS`.
  - `Index::get(height) -> Option<&Link>`.
  - `Store::ancestor(height, digest, lineage) -> Result<Link, Error>`: from the lineage, then the cache, then the index. The link's digest must be `digest`, or it is corruption.
- **Consumes:** `Header` from `kestrel_protocol::header`; `BlockArchive::get` and `first`; `RECENT_HEIGHTS`.

- [ ] **Step 1: write the failing tests**:
  - `index_rebuild_refuses_broken_links`: a pure `Index` test. A run of headers with one parent changed is `Error::Corrupt`, a skipped height is `Error::Corrupt`, and pushes of heights 1 to 12,005 keep 12,000 links with `first` = 6.
  - `recent_index_rebuilt_at_open`: deliver 12 blocks, then reopen the store. A block on the tip whose transaction names block 3 certifies. One naming genesis certifies. One naming a sibling of block 5 is refused with `Recent { index: 0 }`.
  - `index_covers_the_archive_after_handover`: in the existing handover fixture, under `Kept::for_tests`, the store `finish` opens holds links for exactly `retained_from()` …= X (`#[cfg(test)] fn recent_range()`).
- [ ] **Step 2:** run `cargo nextest run -p kestrel-execution recent index_`. Expected: FAIL, because `Index` is not defined yet.
- [ ] **Step 3: implement.**
  - **Rebuild:** `open` builds the index from the archive's headers from `max(floor, h + 1 − RECENT_HEIGHTS)` to `h`, after step 3's archive check and before publishing.
  - **Commit:** `commit` pushes at G2 step 4, beside the archive's `put`.
  - **The walk:** delete the archive read, the `HeaderM1::decode` and the per-step `digest()` from `recent.rs`. `check_recent` walks `Link`s.
  - **Lineage and cache:** the blocks this call executed and the cached blocks give their `Link` from `Pending.header`, whose timestamp now comes from the protocol header.
- [ ] **Step 4: run the tests.** `cargo nextest run -p kestrel-protocol -p kestrel-execution -p kestrel-wallet -p kestrel-node`, then `-p kestrel-sim`. Expected: all pass, including the four existing V2 tests unchanged.
- [ ] **Step 5: finish.** Run clippy on the changed crates. Update the spec, decision 0038, the README and STATUS. Report the rules: one added (the index's link check at rebuild and push) and two removed (D-5's archive walk, and the walk's per-ancestor "another block's header" check, which the link check replaces). Then commit.

**Review budget:** safety code, 3 Codex rounds.

## PR 3b: the builder (BP2)

**Files:**
- Modify `crates/execution/src/ledger/execute.rs`: add the incremental `Execution`, and rewrite `execute` on top of it.
- Create `crates/execution/src/ledger/order.rs` and `ledger/order_tests.rs`.
- Create `crates/execution/src/store/build.rs` and `store/build_tests.rs`.
- Modify `store/recent.rs`: add `window`, and make `check_recent` share its walk.
- Docs: the README, BP2's tests line, and STATUS.

**Interfaces:**
- **Produces:**
  - `ledger::execute::Execution<'a, E, T, S>`:
    - `Execution::new(view: &'a View<..>, params: &'a Params, height: u64, payout: &'a Address) -> Result<Self, Error>`, which checks that the payout's leaf exists.
    - `push(&mut self, tx: &Transaction) -> Result<Result<(), Reason>, Error>`, which leaves the overlay unchanged on `Err`. It checks the tip sum first.
    - `finish(self) -> Result<Executed, Invalid>`, which credits the tips (E3). An overflow there is `Invalid { index: count, Overflow }`.
    - `execute(...)` keeps its signature: `new`, `push` for each transaction until the first `Err` gives `Invalid { index, reason }`, then `finish`.
    - Behaviour change: a transaction that both overflows the tip sum and fails V now reports `Overflow`. The block's verdict and the index are unchanged.
  - `ledger::order::Order<'a>`:
    - `Order::new(pool: &'a [Transaction]) -> Self`, with the pool in arrival order.
    - `impl Iterator<Item = &'a Transaction>`. Each sender's transactions are queued by (nonce, arrival). Each step yields the sender head with the highest tip per byte, ties to the earliest arrival, and then advances that sender whether or not the transaction is included.
  - `Store::window(&self, timestamp_ms: u64, parent: &Link, lineage: &[Pending<S>]) -> Result<BTreeSet<Digest>, Error>`: the ancestors V2 accepts, from the same walk as `check_recent`.
  - `Store::build(self, chain: &Chain, parent: &Digest, context: &[u8], timestamp_ms: u64, pool: &[Transaction]) -> Result<(Self, Result<Vec<u8>, Reject>), Error>`.
- **Consumes:**
  - `validity::check` (which gives the payout from a header with zero roots);
  - `Store::propose(parent, changes, receipts) -> Roots`;
  - `Store::certify`;
  - `block::{tx_root, context_digest, Block::encode, MAX_TXS, BLOCK_MAX}`.

`build` runs in this order:
1. Find the parent: the committed block, or a cached one found by digest. Otherwise `MissingAncestry { from: committed + 1 }`.
2. Build the header skeleton (height, epoch, timestamp, parent, context digest, zero `next_committee`) and run `validity::check` on it. A refusal returns `Reject::Invalid`.
3. Compute `window`.
4. For each transaction from `Order`:
   - stop if it would pass `MAX_TXS` or `BLOCK_MAX`;
   - skip it if its `recent` is not in the window, or if `push` refuses it.
5. `finish` the execution, then compute `propose`'s roots, the `tx_root` and the encoding.
6. `certify(chain, &bytes, &[])`. Return the bytes only if it passes, and otherwise its `Reject`. Nothing else is cached.

- [ ] **Step 1: write the failing tests.**
  - **In `order_tests.rs`:**
    - `order_by_tip_per_byte`: three senders. Tips 10/2,662, 20/4,039 and 10/2,662 come out highest ratio first, then by arrival. The ratio compare must not overflow at `u64::MAX`.
    - `order_keeps_nonces_consecutive`: a sender's nonce 1 with a high tip never comes before its nonce 0. Two transactions with one nonce come out in arrival order.
  - **In `build_tests.rs`:**
    - `builds_valid_blocks`: a pool of every Review Focus 2 case, mixed with valid transfers from four wallets. The built block decodes, passes `validity::check`, certifies and delivers. It holds exactly the valid set, in `Order`'s order. Building twice gives the same bytes (D1).
    - `builder_stops_at_block_limits`: a genesis with 300 funded wallets. Their first-send transfers stop at `BLOCK_MAX`, and 400 transfers from wallets with stored keys stop at `MAX_TXS`. Both certify.
    - `builder_needs_a_held_parent`: an unknown parent digest gives `MissingAncestry`, and the cache is unchanged.
  - **Existing tests:** the ledger tests (`execute_tests`, `effects_tests`) stay as they are and must still pass after the refactor.
- [ ] **Step 2:** run `cargo nextest run -p kestrel-execution order_ build`. Expected: FAIL, because `Order` and `Store::build` are not defined yet.
- [ ] **Step 3:** implement `Execution` and rewrite `execute` on it. Run `cargo nextest run -p kestrel-execution ledger` and confirm the existing tests pass. Then implement `Order`, `window` and `build`.
- [ ] **Step 4:** run `cargo nextest run -p kestrel-execution -p kestrel-node`, then `-p kestrel-sim`. Expected: all pass.
- [ ] **Step 5: finish.** Run clippy. Update the README, the spec's BP2 tests line and STATUS. Report the rules: no rule added (BP2 exists), and none removed. Then commit.

**Review budget:** safety code, 3 Codex rounds.

## PR 3c: the proposal time (BP1) and F6's empty-block rule (BP3)

**Files:**
- Create `crates/node/src/propose.rs`, holding BP1 and its test.
- Modify `crates/node/src/lib.rs` and `crates/node/Cargo.toml`. The latter only if the deterministic runtime's test feature is missing (`commonware-runtime` is already a dependency).
- Modify `crates/execution/src/store/build.rs`: add `EMPTY_PAST` and the BP3 branch. Add `empty_past_k` to `store/build_tests.rs`.
- Docs:
  - the execution spec's BP3 (text above);
  - decision 0038's K line, if it is not already written in 3a;
  - the PR 6 carried-requirements file;
  - the READMEs and STATUS.
  - STATUS: F6's K moves from Open questions to the F6 entry, as approved.

**Interfaces:**
- **Produces:**
  - `kestrel_node::propose::timestamp(clock: &impl Clock, parent_ms: u64) -> Option<u64>`. It returns `None` when `parent_ms + SPACING_MS` overflows. Otherwise it sleeps until `UNIX_EPOCH + (parent_ms + 50) ms`, then returns `max(now_ms, parent_ms + 50)`.
  - `store::EMPTY_PAST: u64 = 256`, exported from `kestrel_execution::store`.
- **Consumes:** `SPACING_MS` from `kestrel_execution::ledger::validity`; `Store::build` from 3b.

- [ ] **Step 1: write the failing tests.**
  - `proposal_timestamp` (node, deterministic runtime):
    - a parent 30 s ahead of the clock returns `parent + 50` once the runtime reaches that time;
    - a parent 10 s behind returns the clock's time with no sleep;
    - `parent_ms = u64::MAX − 10` returns `None`.
  - `empty_past_k` (execution):
    - certify 256 empty blocks above the committed one. Then `build` with a pool of one valid transfer at heights committed + 256 (it includes the transfer) and committed + 257 (empty).
    - then reopen the store and certify the path again from ancestry. The block at + 257 is still built empty.
- [ ] **Step 2:** run `cargo nextest run -p kestrel-node propose` and `-p kestrel-execution empty_past_k`. Expected: FAIL.
- [ ] **Step 3: implement.** In `build`, once the parent is found: if `height − committed > EMPTY_PAST`, take no candidates.
- [ ] **Step 4:** run `cargo nextest run -p kestrel-execution -p kestrel-node`, then `-p kestrel-sim`.
- [ ] **Step 5: finish.**
  - Run clippy.
  - Add the PR 6 file's new requirement: `m1_stall_recover` checks that no block more than K above its proposer's committed height carries a transaction.
  - Update the spec, the READMEs and STATUS.
  - Report the rules: one added (BP3, which the owner ordered), none removed.
  - Commit.

**Review budget:** safety code, 3 Codex rounds. The spec lines in 3a and 3c count against the spec budget of 2 rounds within those reviews.

---

**Order and stacking:** 3a → 3b (stacked: `window` uses `Link`) → 3c (stacked on 3b). Each builds and passes on its own. Estimated hand-written logic, tests excluded: 3a about 150 lines, 3b about 300, 3c about 60. All three must merge before PR 6 (D-5).
