# Codex review: F5, the store prunes its state log

## Round 1 (verbatim)

**APPROVE WITH FIXES**

I found no production behavior changes to request. Both Medium findings concern test coverage.

1. **Medium · Test only. The state-only interruption never prunes the log.** The fixture commits nine small blocks, which leave the state below the first 4,096-operation section boundary. The archive-first case also skips the state step, so it does not reproduce the second interruption point in the new sequence. Use a fixture that crosses a state-log section before the prune, assert that `retained().start` advances, and test reopening after state only and after state plus archive. Certify a child before pruning and verify that it can finalize in a live run and replay from the WAL after reopening. [prune_tests.rs:72](/home/nate/kestrel-f5/crates/execution/src/store/prune_tests.rs:72)

2. **Medium · Test only. The bound is valid, but the test can miss a scheduled prune.** Kestrel uses MMR. In pinned CW, its `sync_boundary` rounds the inactivity floor down by at most 255 operations. The additional chunk steps apply to delayed-merge families. The journal then rounds down to a section, which is already a multiple of 256, so the combined rounding costs at most one section minus one operation. The test’s allowance is conservative. Its size assertion can still pass when an individual scheduled prune is skipped, and an unchanged log start cannot detect an extra call that only advances bitmap metadata. Assert the exact section-aligned start on each scheduled prune and use a test-only prune-call counter or CW’s prune metric to check the cadence. [prune_tests.rs:194](/home/nate/kestrel-f5/crates/execution/src/store/prune_tests.rs:194) · [state/mod.rs:64](/home/nate/kestrel-f5/crates/execution/src/state/mod.rs:64)

3. **Low. The documentation overstates the benchmark evidence.** The 39 sections are an observed M-4 result for the million-account fixture, whose layout has two million records. M-4 measures a standalone state before and after a direct prune. The period test checks retained operations and root equality on reopen, with no timing assertion. Label 39 as an observed result, describe M-4’s scope in Q8, and update STATUS to distinguish the implemented store change from any pending repeat measurement. In Q8, the README and decision 0031, call the prune target the *sync boundary* and explain its alignment to the inactivity floor. Decision 0031 should also include the inactive operations that `Proportional` can leave above the floor. [storage.md:106](/home/nate/kestrel-f5/docs/spec/storage.md:106) · [execution README:38](/home/nate/kestrel-f5/crates/execution/README.md:38) · [decision 0031:20](/home/nate/kestrel-f5/docs/decisions/0031-state-log-pruning.md:20) · [STATUS.md:536](/home/nate/kestrel-f5/docs/STATUS.md:536) · [M-4](/home/nate/kestrel-f5/sim/src/measure/state.rs:260)

The order is sound. State pruning preserves the durable root at the published tip. The archive floor and history boundary let the next eligible call finish after either interruption, with all blocks from `s` through the tip preserved. Pending batches work from the committed floor and their staged changes. WAL recovery opens the retained root and restages later blocks from their recorded changes. Proof jobs own their inputs. Historical sync is the path that can need data the prune removed. CW returns an error, and the client’s existing retry path can move to another peer. [Store pruning](/home/nate/kestrel-f5/crates/execution/src/store/mod.rs:382) · [WAL recovery](/home/nate/kestrel-f5/crates/execution/src/store/recover.rs:156) · [Proof inputs](/home/nate/kestrel-f5/crates/execution/src/store/serve.rs:26) · [Peer retry](/home/nate/kestrel-f5/crates/execution/src/state/sync.rs:199)

Twenty-seven targeted tests passed in an existing binary containing the new tests. The read-only workspace prevented a fresh build of HEAD.
## Round 1: responses

No High and no Medium that changes behaviour, so this is the only round. Each finding is fixed.

1. **The interrupted prune, fixed.** The fixture's blocks each update 256 accounts, so the log crosses a 4,096-operation section before the prune. Each state case asserts that the log's start advanced, to the start of the section holding QMDB's sync boundary. The cases now follow the new order:
   - the state alone;
   - the state and the archive's floor;
   - the state and the archive;
   - the history MMR alone (another order).

   In every case, block 10 is certified before the prune. The WAL replays it after reopening, it finalizes after the completing prune, and the root survives a second reopen.
2. **The cadence and the bound, fixed.**
   - A test-only counter counts the state prunes `prune_retained` makes. It must stay unchanged outside a period and equal the number of periods after each one.
   - Each scheduled prune must leave the log starting exactly at the section holding the sync boundary.
   - The bound is now 3n + one section, per Codex's reading of MMR rounding.
   - A certified child is pending at each prune and finalizes after it.
3. **Documentation, fixed.**
   - Q8, the README and decision 0031 name the sync boundary and its rounding, and decision 0031 counts the inactive operations `Proportional` leaves above the floor.
   - The Limits row gives 40 sections (80 files) as M-4's observation for 10⁶ accounts (2 × 10⁶ records), on a standalone state.
   - Q8 states M-4's scope. The STATUS update separates the store change from M-4's measurement.
