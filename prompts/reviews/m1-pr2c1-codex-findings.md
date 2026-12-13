# Codex findings: M1 PR 2c1, decision 0034 built: the WAL written at commit (#61)

Each round verbatim, then the responses.

## Round 1 (commit 8178945), verbatim

**Verdict — reject.** The cache can turn eviction into a storage error on a valid branch, and cached delivery can write a WAL entry that cannot recover the state it is supposed to commit.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [commit.rs:137](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:137), G1/AP5 | A cache hit can have an evicted ancestor. | Certify 1–33 with genesis committed, then certify 34 with full ancestry. The walk stops at cached 33 even though 1 was evicted. Pinned CW `qmdb/current/batch.rs:1195–1202` requires every unapplied ancestor and returns `StaleBatch`. `propose` has the same issue. | Use a cached base only if its unapplied chain is intact. Otherwise request or rebuild ancestry. |
| High | [commit.rs:304](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:304), G2 | Cached delivery can persist different changes or receipts from those certified. | The digest hashes the header. Delivery uses the cached batch but writes the incoming payload. Change the delivered changes under the same header and crash after the boundary sync. G4 cannot recover the certified root from that WAL. Changed receipts can also reach the archive. | Bind the cached result to the executed payload and verify it before the WAL write. |
| High | [mod.rs:399](/home/nate/kestrel-wt/review/crates/execution/src/store/mod.rs:399), G5/R3 | Pruning can make an honest redelivery halt as corrupt. | At tip `P + 1`, pruning with `b = P` removes `P − 1`, still inside the acknowledgement window. G5 treats the resulting archive miss as a finality conflict. | Keep the archive floor at or below `h.saturating_sub(4)`. |
| Medium | [disk.rs:151](/home/nate/kestrel-wt/review/crates/execution/src/store/disk.rs:151), G4 Limits | The counter limits accepted entries, not reads or frame allocation. | CW opens and decodes older sections before the filter. Recovery rereads `h` and sometimes `h − 1`. `init_at_most` replays its retained prefix. CW `variable.rs:831–868` buffers the disk-declared frame length before applying the codec bounds. | Use bounded CW frame recovery, skip obsolete sections before decoding, and arrange one read per retained entry. |
| Medium | [recover.rs:183](/home/nate/kestrel-wt/review/crates/execution/src/store/recover.rs:183), G4 | A section can contain two entries and still open. | CW append permits multiple frames. Two copies at `h` plus one at `h − 1` pass the count limit, and `near.insert` replaces the first offset. | Reject repeated sections during replay and require an empty section before append. A repaired zero-length section is safe to reuse. |
| Medium | [commit.rs:107](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:107), `CLAUDE.md` | An active rebuild allocates one layer per supplied height. | Decision 0034 records unbounded speculative depth. AP5’s 64-height pause measures finalized lag, so it cannot bound this allocation. Current production network reachability is **unverified**. | Establish a bounded rebuild design before wiring network ancestry. |
| Medium | [commit.rs:306](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:306), G5.3 | An uncached finalized block that fails existing root checks returns `Reject`. | The sim stops on that result, but the store API returns a usable handle. The plan schedules full BV1 validation for 2d. | Map existing finalized-block validation failures to `Error::Corrupt`. Keep gaps as `Reject::Height`. |

Pinned CW `variable.rs:435–470` and `manager.rs:54–82` remove the suffix newest-first. Tokio and io_uring sync the containing directory before returning. An interrupted removal is repeatable from a fresh scan. For consistent payloads, the commit ordering supports recovery to the old tip before the boundary and completion of the new tip after it. Test execution is **unverified** in this read-only review.

**Missing tests**

- Certify a child of a cached parent whose grandparent was evicted. The current eviction test commits the evicted block first.
- Review Focus 4 uses a never-cached fork. Evict its parent, advance the competing branch, then prove refusal before execution.
- Review Focus 5 covers both window edges. Add redelivery after a prune at a period boundary.
- Interrupt G4 step 5 during removal, restart, redeliver, and count one frame. The current test restarts after removal completes.
- Inject a duplicate at `h` within the count limit, and deliver altered changes or receipts under a cached header across a crash.

**Anything to simplify**

- Replace `Replay.near`’s kind-bearing vector and digest-keyed map with one slot per expected height.
- Keep the configuration fingerprint’s WAL layout string stable. `MAX_REPLAY_BLOCKS` already changes the ID.

## Round 1 responses

Rejected, with three Highs. All three are fixed, each with a test that fails without its fix. Of the four Mediums, three are fixed and one is answered from decision 0034. This was round 1 of the 3 that safety code allows. Round 2 reviews these fixes.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | A cache hit can have an evicted ancestor | **Fixed by keeping the cache closed under parents.** Past `MAX_EXECUTED`, `evict` removes only a block that no cached block builds on, lowest height first. So every cached block's parent is cached or committed, as CW's `MerkleizedBatch::new_batch` requires (`qmdb/current/batch.rs:1195–1202`, verified at the pin). The cached-base check in `ancestors()` and `propose` needs no change. In one long chain the newest block is the one evicted, so the blocks G5 commits next stay cached. `assert_closed` checks the invariant after every certification in `executed_states_capped` and `evicted_state_executed_again`; the latter certifies 36 blocks, past the cap. With the old `pop_first`, both tests fail. |
| 2 | High | Cached delivery can write a payload other than the one certified | **Fixed.** `Pending` keeps the block it was executed from, and `commit` writes that block to the WAL and the archive. `deliver` uses a cached state only if the delivered block equals the cached one, payload included. Otherwise it executes the delivered block again, and a finalized block that fails G1's checks is `Error::Corrupt` (see #7). New test `delivered_payload_checked_against_its_roots`: altered changes, then altered receipts, under block 1's header, both cached and after a restart, halt before the WAL; the certified block then commits. It fails if the cache is used without the equality check. |
| 3 | High | Pruning can remove a block inside the acknowledgement window | **Fixed, per the owner's decision (2026-12-13, "R3 keeps window").** `capped_at` lowers b to at most `tip.saturating_sub(MAX_PENDING_ACKS)` instead of the tip's parent. The window holds the parent, so Y2's range is still never empty. The spec's R3 line says so. `retention_capped_at_span_max` covers tip − 5, tip − 4, the tip and past it, and a tip below the window. New test `redelivery_after_prune_keeps_the_window`: at tip 10 with P = 8, a prune past the tip keeps 6 … 10, each block there is answered again before and after a restart, and 5 halts. With the tip's parent as the bound, the test fails, because the prune drops 6 and 7. Archive, serve and prune tests that pruned at tip 9 now prune at tip 12, so they still cross a period. |
| 4 | Medium | The counter bounds accepted entries, not reads | **Fixed.** `Wal::init` counts every frame CW replays across the whole log, not just those from h − 1 up. So at most 3 entries are decoded, and a 4th halts right after its decode. `init_at_most` then replays at most the 2 retained entries, and `open` reads h's entry once more by offset, so the number of reads is a constant. A frame's length comes from disk, and CW's paged reader fills only up to the blob's end (`ensure`, `runtime/utils/buffer/paged/read.rs:525–536`), so a corrupt length allocates at most the blob's size on disk. The disk is not network input. `restart_reads_up_to_the_replay_bound` adds the "old and next" case: entries 1, 2, 3 (a stop before the WAL prune) plus 4. The old count, which skipped sections below h − 1, opened that log. |
| 5 | Medium | A section can hold two entries | **Fixed at replay.** Two entries at one height are corruption: replay runs in section order, so a duplicate is the next frame. New test `restart_halts_on_two_entries_at_one_height` covers a second entry at h, within the count, and a second at h + 1 on a store at genesis, also within the count. It fails without the check. No append-time check was added. G2 appends only at h + 1, after G4 step 5 has removed and synced any entry there, so the replay check is the one place a duplicate can show up (rule 2: no second rule for the same fact). |
| 6 | Medium | A rebuild allocates one layer per supplied height | **Not changed in this PR. It needs the owner before 2d wires ancestry from marshal.** Decision 0034 §4 already records this as accepted: "no Kestrel bound refuses or delays certification for space" (so O-E3's halt cannot occur), and "Active rebuilds have no established bound." A cap on the walk would be a new refusal that could block certification during a long run of unfinalized views, which is the halt that decision rules out. 2c1 wires no network ancestry; the store's `ancestry` comes from its caller. So this goes to STATUS as an open question for 2d: AP5's rebuild depth against the hard rule that network input never causes unbounded allocations. |
| 7 | Medium | An uncached finalized block that fails root checks returns `Reject` | **Fixed.** `deliver` maps a G1 failure of the next finalized block to `Error::Corrupt` (BV3). A gap is still `Reject::Height`. Covered by the "executed again" half of `delivered_payload_checked_against_its_roots`, which fails if the failure is returned as `Reject`. |
| — | Missing test | A child of a cached parent whose grandparent was evicted | **Ruled out by #1, and checked.** With the cache closed under parents, that state cannot arise. `assert_closed` runs after each certification past the cap. |
| — | Missing test | A foreign fork whose parent was evicted after the competing branch advanced | **Applied** in `certify_refuses_foreign_branch`. 1b and 2b are certified, then dropped when block 1 commits. 3b's ancestry leads to 1b with 2b's changes altered, and the result is `ForeignBranch`, not `StateRoot`, so the refusal comes before anything executes. |
| — | Missing test | Redelivery after a prune at a period boundary | **Applied:** `redelivery_after_prune_keeps_the_window` (#3). |
| — | Missing test | Interrupting G4 step 5's removal | **Applied:** `interrupted_removal_reopens`. The blob removal fails, the next open removes the entry, the block is delivered again, and its height holds exactly one frame. The deterministic runtime injects no fault into the removal's directory sync; that sync belongs to the runtime. |
| — | Missing test | A duplicate at h within the count; an altered payload under a cached header across a crash | **Applied:** #5 and #2. |
| — | Simplify | One slot per expected height in `Replay` | **Applied.** `Replay` has `parent`, `tip` and `next`. `open` checks h's digest against the record, and h − 1's header comes from the replay, so it is not read again. |
| — | Simplify | Keep the WAL layout string stable | **Applied.** `state/config.rs` is unchanged from main; the ID changes only through `MAX_REPLAY_BLOCKS`. |

Commonware checks (process rule 1):
- The cache follows CW's batch-chain rule rather than adding its own.
- Rewinding uses CW's `init_at_most`, which removes the suffix newest-first and can be repeated (Codex, at the pin).
- Frame buffering is CW's own and is bounded by the blob's size.

Rules added:
- Only a leaf is evicted from the cache (it replaces "lowest height first").
- `deliver` uses a cached state only if the block is equal, payload included.
- Two WAL entries at one height are corruption.
- R3 keeps G5's window (it replaces "keeps the tip's parent").

Rules removed:
- The WAL layout string's change.
- `Replay.near` and its map.
- The frame filter below h − 1.


## Round 2 (commit 3bfce22), verbatim

**Verdict — reject.** G5 now binds delivery to the executed payload. G1 still accepts a different payload on a cache hit, and round two drops an unconditional WAL corruption check.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [commit.rs:98](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:98), G1 | Certification can succeed for an unexecuted payload. | Certify a valid block, then submit the same header with altered changes, receipts, or an oversized payload. The digest-only hit returns success before bounds and root checks. `origin/main` executed before taking the hit. Production network reachability is **unverified**. | Reuse the exact-block check from delivery. Validate mismatches and preserve the cached batch that descendants already reference. |
| Medium | [recover.rs:226](/home/nate/kestrel-wt/review/crates/execution/src/store/recover.rs:226), G4 | Restart accepts a malformed WAL parent header once QMDB is at the boundary root. | `8178945` decoded the parent and checked its section height unconditionally. Now both checks run only when QMDB needs reapplication. A complete frame with a wrong header version or height can survive restart. | Decode each replayed header once and validate its section height before storing the slot. |
| Medium | [disk.rs:150](/home/nate/kestrel-wt/review/crates/execution/src/store/disk.rs:150), WAL Limits | The three-entry counter leaves restart reads and allocation above the stated limits. | A legal three-entry WAL can incur six decodes: three on replay, one `get`, two on `init_at_most`. Pinned CW `variable.rs:831–868` buffers the disk-declared frame before codec validation, up to roughly 4 GiB for a sufficiently large blob. `Manager::init` also opens every section before counting begins. | Bound section setup and frame length in CW before buffering. Avoid repeat decodes or state the actual read bound in the spec. |
| Medium | [commit.rs:117](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:117) | Round two adds quadratic eviction work to a long rebuild. | All rebuilt layers enter `pending` before eviction. Every removal rebuilds the parent set over the remaining map. `execute` also clones each layer’s full payload. | Track leaves and update parent counts as each leaf is removed. Move payloads into `Pending`. |
| Low | [handover.rs:137](/home/nate/kestrel-wt/review/crates/execution/src/store/handover.rs:137), Y5 | The public handover API accepts a floor that omits part of G5’s window. | At `X = 12`, `b = 11` passes `begin` and G4’s parent-floor check. A finished store can then classify an honest height-8 delivery as corrupt. Y5 callers using `retention` are safe. | Enforce Y5’s window precondition in `begin`. |

**Round-two verification.** Pinned CW `qmdb/current/batch.rs:1195–1202` confirms the ancestor requirement. Every cached parent edge decreases height, so a leaf exists and each eviction shrinks the cache. Height-ordered `drop_stale` retains only descendants of the committed tip. G5 compares header bytes, changes and receipts, commits the executed payload, reports failed validation as corruption and refuses gaps as `Reject::Height`.

R3’s saturated arithmetic preserves the window, Y2’s nonempty range above genesis, Y5’s span and G4’s floor check, including at `u64::MAX`. The three-frame WAL limit admits the legitimate crash states checked. Before the boundary advances, the third frame can be `h + 1`. After publication and before pruning, it can be `h − 2`. Genesis and kind-1 handover start with one frame. Pinned CW removes the suffix newest-first and syncs directory removal before returning.

By inspection, both cache tests catch the old eviction rule. The payload test catches removal of the G5 equality guard or corruption mapping. The retention tests catch the old floor. The duplicate and “old and next” cases catch removal of their respective replay checks. Test execution and mutation runs are **unverified**.

**Missing tests**

- Recertify a cached header with altered or oversized payload.
- Reopen with fully applied state and a complete WAL parent frame containing a malformed header.
- Exercise a valid duplicate at the oldest window height after a prune that actually removes a section, and after handover.

**Anything to simplify**

- Store parsed headers in replay slots and update the stale parent-only retention comments.

## Round 2 responses: stopped under process rule 3

Rejected, with one High. I checked it against the code. At `commit.rs:98`, `certify` returns success when the header digest matches a cached state, before any bound or root check, so a different payload under the same header certifies without being executed. The committed-height path does the same.

This is the second round in a row with a High in the same place: the executed-state cache and its payload binding (round 1's H1 and H2, now this one). So nothing more was patched. Rule 3 asks for a simpler design and a report to the owner, and that is below.

**Why it recurs.** The store identifies an executed block by its header digest, and the header does not bind the test-path block's changes and receipts. Every lookup by digest therefore needs its own payload check:
- the cache hit in `certify`;
- the cache hit in `deliver`;
- the committed path;
- the walk's cached base.

Round 1 added a check at `deliver`; round 2 found the one missing at `certify`. 2d's real blocks have the same shape: the block digest hashes the header alone (protocol.md, "What the digest binds"). So a digest hit there would skip BV1 for another body under the same header.

**Proposed simpler design: bind the body once, at the store's entry, then let the digest be the only identity.**
- **Real blocks (2d).** BV1's body checks are hashes and need no execution: `tx_root` over the transactions and `context_digest` over the context. They run first in `certify` and `deliver`, before any lookup. Two bodies that pass them cannot share a header, so every digest lookup after that is sound, the committed path and the walk included. Changes and receipts are execution's output, never its input, so the WAL and the archive always hold what was executed. That matches the owner's "keep header" WAL entry.
- **The 2c1 test path, until then.** The test block gets the same binding: its header's `tx_root` = H(changes ‖ receipts), checked first.
  - Rule added: a body is bound to its header at the store's entry.
  - Rules removed: `deliver`'s payload equality check, and `Pending`'s copy of the block, which existed only to make that comparison.
- **Alternative: fold 2c1 into 2d,** so only real blocks reach the store. That is one large PR.

**Rest of round 2**, held until the design is chosen:
- **Medium, WAL parent header not checked when QMDB is at the boundary root.** To be fixed: decode each replayed header once in `Wal::init` and check its section height. This also takes the suggested simplification of parsed headers in the replay slots.
- **Medium, the restart read bound.** The real bound is 6 decodes of at most 3 entries, plus CW's frame buffering, which is limited by each blob's size on disk. Proposed: state that bound in the Limits row rather than patch CW.
- **Medium, quadratic eviction after a long rebuild.** To be fixed: evict from a leaf set kept as blocks are inserted, and move payloads into `Pending` instead of cloning them.
- **Low, `begin` accepts a floor inside G5's window.** To be fixed: `begin` refuses b > X − 4, as `retention` gives.

## Round 2 responses, after the owner's decisions (2026-12-13)

The owner approved design (A): the body is checked against the header once, at entry, and the digest is the only identity afterwards. Round 2's other fixes apply too. Round 3 is the last.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Certification can succeed for an unexecuted payload | **Fixed by (A).** `block::admit` runs first in `certify`, in `deliver` and for every ancestry block. It reads the header, bounds the counts and size, and requires `tx_root` = `body_root(changes, receipts)`, which is H("KESTREL-TEST-BODY", changes ‖ receipts) until 2d's BV1. After `admit`, every digest lookup (cache, committed, the walk's base) is sound. `deliver`'s payload comparison and `Pending`'s copy of the block are deleted, and `commit` takes the delivered block. New test `another_body_under_a_held_header_refused`: another body and an oversized one, each under a cached header and under a committed header, are refused and nothing changes. With `admit` reverted to a header-only read in `certify`, it fails, as does the new "body" case of `certify_rejects_and_writes_nothing`. `delivered_payload_checked_against_its_roots` fails if `deliver` skips `admit`. |
| 2 | Medium | Restart accepts a malformed WAL parent header | **Fixed.** `Wal::init` decodes each replayed header once and requires its height to equal its section. The slots hold the parsed `Header`, so `open` no longer reads it again (the suggested simplification). New test `restart_halts_on_malformed_wal_parent`: a parent frame with a wrong version byte, and one at another height, with the state already at h. Both halt, and the height case fails without the check. |
| 3 | Medium | The read bound is not what the spec states | **Stated in the spec, not patched.** The Limits row now gives the real bound: at most 6 decodes (3 in the replay, h again, up to 2 when G4 step 5 rewinds), each frame buffered up to its blob's size on disk. Opening every section before counting, and buffering a frame by the length declared on disk, are Commonware's own journal behaviour and are bounded by what is on disk. No network input reaches them. |
| 4 | Medium | Quadratic eviction after a long rebuild | **Fixed.** `evict` counts children once, keeps the leaves in an ordered set, and adds a parent when its last cached child goes, so it runs in O(n log n). `execute` no longer clones the block, because `Pending` no longer holds one. The cache tests' `assert_closed` fails if a parent is not added back as a leaf. |
| 5 | Low | `begin` accepts a floor inside G5's window | **Fixed.** `begin` refuses b > X.height − `MAX_PENDING_ACKS`, and Y2 step 2 says so. `handover_refuses_steps_out_of_order` checks X − 3, X and X + 1, and fails with the old bound. `assert_handed_over` redelivers the whole window at X after a handover. |
| — | Missing test | Recertifying a cached header with another or oversized body | **Applied** (#1). |
| — | Missing test | A malformed WAL parent with the state already applied | **Applied** (#2). |
| — | Missing test | A duplicate at the window's oldest height after a prune that removes a section, and after handover | **Applied.** `redelivery_after_prune_keeps_the_window` continues to tip 12: the prune removes 0 … 7, blocks 8 … 12 are answered again, and 7 halts. The handover case is in `assert_handed_over`, used by `handover_opens_at_x` and the crash tests. |
| — | Simplify | Parsed headers in the replay slots | **Applied** (#2). Stale comments about keeping only the tip's parent were updated in R3, `capped_at` and `begin`. |

Rules added:
- the body check at entry, which replaces the per-site payload checks;
- a WAL header must decode at its section's height;
- handover's b ≤ X − 4, which replaces b < X.

Rules removed:
- `deliver`'s payload equality;
- `Pending.block`;
- `check_size` inside `execute` (`admit` does it once);
- `decode_at` in `open`.


## Round 3 (commit 5172ae0), verbatim

**Verdict — reject.** Design (A) closes the original bypass for ordinary live blocks. Synthetic genesis can still seed the committed digest with a body that was never executed. That leaves a High in the same area at the final review round, so process rules 3 and 4 call for returning it to the owner.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [recover.rs:124](/home/nate/kestrel-wt/review/crates/execution/src/store/recover.rs:124), G1 | Synthetic genesis bypasses body admission. | `create_executed` accepts a header whose state and receipt roots describe body A and whose `tx_root` commits to body B. It executes A. A later `certify` of B passes `admit` and succeeds by committed digest, including after restart. Production network reachability is **unverified**. | Run `admit` before committing synthetic genesis. |
| Medium | [commit.rs:300](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:300), AP3 | Protocol genesis redelivery returns `Corrupt`. | `Store::create` uses the protocol’s empty transaction BMT root. `deliver` requires the synthetic body hash before reaching the acknowledgement window. AP3 includes genesis delivery. | Validate protocol genesis against its configured canonical body before the digest lookup. Preserve its protocol header. |
| Medium | [recover.rs:179](/home/nate/kestrel-wt/review/crates/execution/src/store/recover.rs:179), G4 | Restart can publish a mismatched WAL body. | With QMDB at the boundary root and the archive entry missing, a codec-valid, checksummed WAL frame with altered receipts is used to rebuild the archive. Recovery checks neither body commitment nor receipt root. CW validates framing and codec bounds. | Validate ordinary kind-0 bodies before recovery writes. Use the receipt root for kind 1, which has no changes, and handle protocol genesis separately. |
| Medium | [commit.rs:54](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:54) | Admission can panic before refusing an oversized value. | Counts are bounded before `entry_bytes`, but value lengths are not. Pinned CW `codec/types/primitives.rs:190` panics when sizing a vector longer than `u32::MAX`. Admission extends this path to cache hits and walked ancestry. | Check value lengths before invoking the codec. |
| Low | [commit.rs:300](/home/nate/kestrel-wt/review/crates/execution/src/store/commit.rs:300), G5.2 | A gap with a decodable header and invalid body returns `Corrupt` instead of `Reject::Height`. | Body admission runs before the gap check. | Decode the header, refuse gaps, then check the body before any digest lookup. |

For ordinary blocks, both certification hits and both delivery hits follow admission. The ancestry walk admits each consumed block and uses previously validated cached bases. `propose` takes a parent digest and computes roots for new inputs. At the pin, map and vector counts, tagged options, length-prefixed values, and fixed-width keys and receipts make the body encoding unambiguous. Every cached parent edge decreases height, so leaf eviction preserves parent closure and terminates at 32.

Genesis, kind-1 handover, and the pre-prune WAL state pass the replay checks by inspection. Six successful entry decodes is the correct maximum. Pinned Commonware still opens sections before the count and buffers each disk-declared frame up to available blob bytes. Test execution is **unverified**.

**Missing tests**

- Synthetic genesis with split commitments, and protocol genesis redelivery after reopen.
- A checksummed WAL frame with wrong receipts and a missing archive entry.
- A malformed-body gap and altered-body redelivery inside the acknowledgement window.
- Value-length refusal before codec sizing.

## Round 3 responses: budget spent; stopped under process rules 3 and 4

Rejected, with one High. Round 3 was the last of safety code's three, and this is the third round in a row with a High in the same area: what binds a block's body to its digest. So no more rounds run and nothing more was patched. Each finding was checked against the code:

| # | Severity | Finding | Verified | Where it can be reached |
| --- | --- | --- | --- | --- |
| 1 | High | A synthetic genesis bypasses `admit` | Yes. `commit_genesis` checks the roots against the body it executes, never `tx_root`. | `create_executed` only: the sim and tests. D-3 puts it behind `test-utils` in 2d. Not reachable from the network. |
| 2 | Medium | A redelivered protocol genesis is `Corrupt` | Yes. `Store::create`'s header carries the protocol's empty `tx_root`, not `body_root` of the genesis changes. | Once marshal delivers genesis to a `Store::create` store (AP3). Nothing does yet: the sim uses `create_executed`. |
| 3 | Medium | Restart can rebuild the archive from a WAL frame with altered receipts | Yes. The archive's rewrite in step 3 does not check the receipts root. | Only through a checksummed frame that was altered, which is tampering or a bug. |
| 4 | Medium | Sizing can panic on a value over `u32::MAX` bytes | Yes. `entry_bytes` runs before any value bound. | A caller's in-memory block. 2d's blocks are decoded under bounds. |
| 5 | Low | A gap with a bad body is `Corrupt`, not `Reject::Height` | Yes, from the order in `deliver`. | Marshal delivers in order, so a gap is already a fault. |

**Why it recurs.** Findings 1 and 2 come from the test path's stand-in body commitment. `body_root` hashes changes and receipts that a caller supplies, so every way a block enters needs it: consensus, genesis, and disk. The real protocol genesis does not use it. 2d replaces it with BV1's checks on real blocks. There, changes and receipts are execution's outputs, never its inputs, and genesis's `tx_root` is the empty root over its zero transactions, so it is consistent by construction.

**Options for the owner:**
- **(a) Recommended. Accept 2c1 with 1 and 2 left to 2d, where the stand-in is deleted.** 3, 4 and 5 are small and local, so apply them now without a fourth round, each with a failing-first test:
  - restart checks the receipts root before rewriting the archive;
  - `admit` checks value lengths before sizing;
  - `deliver` refuses a gap before checking the body.
- **(b) Fix all five now and grant a fourth round.** Finding 2 then needs a height-0 rule: genesis is answered by its digest alone, because the store built or checked it at creation.
- **(c) Fold 2c1 into 2d,** so the store only ever sees real blocks. One large PR.

## Owner's decision on round 3 (2026-12-13): option (a)

2c1 is accepted with the genesis High and Medium open and assigned to 2d. The three local fixes were applied test-first, with no fourth round:

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | A synthetic genesis bypasses `admit` | **OPEN, assigned to 2d.** 2d deletes the stand-in body hash, so changes and receipts are execution's outputs, never its inputs. 2d adds two tests: a redelivered protocol genesis is accepted, and a different body under the genesis digest is refused. D-3's CI guard, which keeps `test-utils` out of release builds, lands in or before 2d. |
| 2 | Medium | A redelivered protocol genesis is `Corrupt` | **OPEN, assigned to 2d,** with #1. |
| 3 | Medium | Restart can rebuild the archive from a WAL frame with altered receipts | **Fixed.** `open` checks h's WAL receipts against its header's receipts root right after reading the frame, before any store moves. This applies to every kind, genesis included. Test `restart_checks_wal_receipts_before_the_archive`: block 2 stops after the QMDB commit, and its WAL frame is rewritten with one more receipt. Restart halts, and without the check it rebuilt the archive from that frame. |
| 4 | Medium | Sizing can panic on a value over `u32::MAX` bytes | **Fixed, with no new rule.** The value-length check moved out of `State::stage` into `state::check_values`, which both `stage` and `check_size` call, before the block is sized or hashed. New case "long value" (`VALUE_MAX` + 1 bytes, the header unchanged) in `certify_rejects_and_writes_nothing` gives `Changes(ValueLength)`. Before the fix it gave `TxRoot`, because the body was hashed first. |
| 5 | Low | A gap with a bad body is `Corrupt`, not `Reject::Height` | **Fixed by reordering.** `deliver` reads the header, refuses a gap, then calls `admit_body` (the body half of `admit`). Test `delivery_refuses_a_gap_before_its_body`: a gap with another body gives `Reject::Height`, and another body under a committed header in the window halts. Before the fix, the gap case panicked on the `Corrupt`. |

Rules added: restart checks the receipts root.

Rules moved, not added: the value-length rule, and the gap check, which now comes before the body check.

Rules removed: none.
