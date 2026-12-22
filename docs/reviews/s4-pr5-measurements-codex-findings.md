# Codex findings: S4 PR 5, the measurements S4 reports

## Round 1 (prompt `s4-pr5-measurements-codex.md`), verbatim

**REQUEST CHANGES**

1. **Medium (changes benchmark behaviour) — T1’s replies fail wallet verification.** The proofs verify against the database’s scheme-1 root, but the latest header in each reply contains a filler `state_root`. The wallet would reject both replies at S1. Set the header’s `state_root` from the measured database before signing it, then decode each encoded reply and verify its proof against the bundled header and requested account. [t1.rs:196](sim/src/measure/t1.rs:196) · [mod.rs:186](sim/src/measure/mod.rs:186)

2. **Medium (changes benchmark behaviour) — The receipt size bound is too low.** The last receipt in a 403-receipt block needs only four BMT siblings because Commonware omits self-paired siblings. Receipt index 0 needs nine. With the same MMR paths and 249-byte header, that gives **1,619 B** and **2,067 B**, respectively. Measure and verify the longest branch, then scope the published bound to the fixture’s header width and anchor range. RT1 caps the retained span, so an older chain can have an anchor height above `2²²`. [receipt.rs:40](sim/src/measure/receipt.rs:40) · [wallet-trust.md:612](docs/spec/wallet-trust.md:612)

3. **Medium (changes benchmark behaviour) — The cold proof timings mix cache states.** The test evicts once after QMDB opens, then runs 1,000 present proofs followed by 1,000 absence proofs. Open can populate QMDB’s own cache, early proofs warm the OS cache, and the absence pass inherits both effects. The restart uses a fresh process, but `dd` success confirms only that Linux accepted eviction advice. Sync the files before eviction, check page residency before timed open, and use independently prepared cold starts for each proof class. If retaining the current procedure, label the results as passes after an eviction request and rerun before publishing a cold latency bound. [state.rs:164](sim/src/measure/state.rs:164) · [state.rs:317](sim/src/measure/state.rs:317) · [Linux `posix_fadvise` documentation](https://man7.org/linux/man-pages/man2/posix_fadvise.2.html)

4. **Medium (changes benchmark behaviour) — The full-block fixture exceeds G1’s byte cap.** The 1,465 values plus their 32-byte keys alone total 2,109,600 bytes, exceeding the 2 MiB WAL-entry cap before framing, headers, or receipts. `State::stage` bypasses that cap, so the reported peak and latency describe a synthetic QMDB batch. Build a legal full-block fixture, assert `Block::entry_bytes() <= MAX_ENTRY_BYTES`, and rerun the phase. [state.rs:20](sim/src/measure/state.rs:20) · [state.rs:350](sim/src/measure/state.rs:350)

5. **Medium (changes benchmark behaviour) — F5 attributes whole-directory growth to the state log and compares different workloads on restart.** The 912 B/update figure sums every partition’s logical file length. The projection is arithmetically correct at **47.28 GB/day** for 600 updates/s, but it inherits that attribution. The first restart also appends the large batch, and the second follows 100 more blocks and pruning. Measure `million-state-log` separately and time unpruned and pruned copies of the same committed state with an open-only child. Report the current 75.0 s and 57.8 s as observations from different snapshots until that comparison is available. [state.rs:276](sim/src/measure/state.rs:276) · [STATUS.md:536](docs/STATUS.md:536)

6. **Medium (documentation only) — Rule 5 overstates what the benchmark establishes.** The 1.37 ms maximum comes from serial QMDB proof construction. It leaves queueing, receipt jobs, wallet self-checks, framing, and concurrent commits unmeasured. Keep the current constants as S4’s decision and remove the claim that the benchmark demonstrates a full queue drains within the deadline. The fresh child and `clear_refs=5` are sound for approximate phase RSS. The open reading is an immediate snapshot, and the 110–135 MiB estimate is baseline-subtracted child RSS. That supports the narrow conclusion that the measured QMDB workload alone cannot decide between 8 and 16 GB. [storage.md:84](docs/spec/storage.md:84) · [STATUS.md:496](docs/STATUS.md:496) · [Linux `/proc` documentation](https://www.kernel.org/doc/html/latest/filesystems/proc.html)

7. **Low — T1’s byte accounting matches the Sizes list, but the scenario label is wrong.** The totals count the checkpoint, its header and committee, seven bundles, and one proof reply with the latest header and finalization exactly once. At the fixture’s cadence, the checkpoint is about **7.5 days** old, and each total covers one proof kind. Label the Sizes row accordingly, state how the under-1-MB check applies to each proof kind, and update the test-plan introduction to reflect decision 0030’s split between S4 fixtures and M3 live T1. [t1.rs:184](sim/src/measure/t1.rs:184) · [wallet-trust.md:615](docs/spec/wallet-trust.md:615)

The standalone state and receipt proofs use the real wallet codecs and verify against the intended roots. The T1 layouts match the spec, including the 100-byte coding commitment, and the weighted verifier independently reconstructs the V2 finalize message. Dropping `10⁷` is consistent with rule 1 and decision 0030.

The current CI and nightly commands exclude the measurements. The parent owns the temporary directory and attempts removal during ordinary panic unwinding, including when the child fails. The crate-level `cfg(test)` keeps the measurement `unwrap` and `expect` calls out of production builds. This was a static review. I checked the arithmetic and `git diff --check` and did not rerun the ignored benchmarks.
## Round 1: responses

No High. Every finding is fixed, and the measurements were re-run. The Mediums changed what the measurements report, not the node, so round 2 checks the fixes.

1. **T1's replies, fixed.** The latest header carries the measured state's scheme-1 root. The test decodes each reply frame and the wallet verifies its proof against the bundled header's `state_root` for the account asked about. The byte counts are unchanged.
2. **Receipt branch, fixed.** The receipt proved is the one with the longest BMT branch (index 0, nine siblings): 1,619 B at 7 days and 2,067 B at 2²² − 1. The Sizes row now names the 249-byte header and anchors below 2²², and says that each doubling of the chain adds at most two digests and a longer header adds its bytes.
3. **Cold timings, fixed.** Each of 100 proofs per kind is built after its own eviction. The state's files are synced first, and `fincore` confirms no byte is left cached. Then come 1,000 warm proofs per kind, after one untimed pass over the same keys. Each restart opens from an evicted page cache, checked the same way.
4. **Full block, fixed.** The block is a real `Block`: 403 receipts and 1,465 changes, of which as many are new key records (1,413) as keep `entry_bytes()` within `MAX_ENTRY_BYTES` (2,095,843 B, asserted).
5. **F5's attribution and restarts, fixed.**
   - Growth is counted over the state log's partitions alone: 911 B per update. Every other file added nothing.
   - The restarts are open-only children over one committed state, before and after QMDB's prune: 112.1 s and 74.2 s from the evicted drive.
   - The same run with the files in RAM separates the CPU part: 29.2 s and 19.6 s.
   - The first run's 75.0 s and 57.8 s are reported as observations from other snapshots. The drive had taken about 14 GB of writes that day.
   - The 10⁶ measurement moved to `sim/src/measure/million.rs`, to keep each file under 500 lines.
6. **The Limits claim, fixed.** S4 keeps the values as its decision. The text says that S4 measured serial state-proof builds only, and that queueing, receipt jobs, the self-check, framing and concurrent commits are M1's. STATUS narrows the memory conclusion to "the measured QMDB workload alone does not decide between 8 and 16 GB".
7. **T1's label, fixed.**
   - The latest header is the first of the seventh epoch after the checkpoint's, about 7 days on, which covers a 6-day-old checkpoint. The Sizes row says so, and gives both totals at 20 members as each under 1 MB.
   - The test plan's introduction states decision 0030's split: fixtures in S4, live T1 in M3.

## Round 2 (verbatim)

**REQUEST CHANGES**

1. **Medium (changes benchmark behaviour) — The cold timings accept samples with resident file pages.** Both the restart and proof loops time the operation regardless of the `fincore` result. The proof loop also keeps a single open QMDB instance, so QMDB’s internal cache can carry across samples even when Linux reports zero resident file pages. In a local tmpfs-backed check, `dd` succeeded and `fincore` still reported all 8,192 bytes resident. Require zero resident bytes before accepting a disk sample, and describe those timings as Linux page-cache-cold with QMDB already open. Give tmpfs an explicit RAM mode that reports residency and skips the cold proof series. Label 29.2 s and 19.6 s as tmpfs open times. Reconcile rule 4’s rested-drive requirement with STATUS reporting 14 GB of earlier writes, and rerun on a rested drive if that requirement stands. [million.rs:118](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:118) · [million.rs:228](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:228) · [million.rs:246](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:246) · [decision 0030:18](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0030-s4-measurements.md:18) · [storage.md:393](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:393) · [STATUS.md:498](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:498)

2. **Medium (changes benchmark behaviour) — The growth run starts from the full-block child’s modified state and overcounts updates.** The two open-only restarts use the same committed state before and after pruning. The later `full` child durably inserts 1,413 new key records into that directory before the growth baseline is taken. The byte delta correctly isolates the state-log partitions, but the fixed denominator is 15,000 and the sampled keys yield 14,998 distinct per-block writes because two blocks each contain a duplicate. Run growth and full-block application on independent copies of the pruned state, and generate 150 distinct keys per ordinary block or divide by the sum of the actual change counts. Refresh F5 from that run. The published 47 GB/day conversion is correct for 911 B/update at 600 updates/s. [million.rs:292](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:292) · [million.rs:327](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:327) · [million.rs:355](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:355) · [STATUS.md:555](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:555)

3. **Medium (documentation only) — “Largest block G1 accepts” overstates the fixture.** The real `Block` and `entry_bytes()` assertion fix the round-one size violation. The search maximizes the count of 1,408-byte key records in this particular mix and leaves 1,309 bytes of WAL capacity. The header also contains filler parent and root fields that G1 checks. The timed path stages and applies `block.changes` directly through QMDB. Call it a **near-cap QMDB batch with maximum change and receipt counts**, and scope the timing and RSS figures to state staging and application. [million.rs:181](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:181) · [million.rs:292](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:292) · [commit.rs:111](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/crates/execution/src/store/commit.rs:111) · [STATUS.md:499](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:499)

4. **Medium (documentation only) — The T1 test plan still claims socket and handoff verification.** The reply fix holds. The fixture puts the measured state root in the signed header, decodes the encoded reply, and verifies the proof against that header and the requested key. It separately checks the quorum certificates and checkpoint signature. The seven-day fixture is a byte-budget case beyond the 153-hour checkpoint adoption window, and the test sums encoded objects in-process. Describe those checks in Sizes and decision 0030, remove the socket and verified-handoff claims for S4, and make the 1 MB threshold explicit for each separately measured proof case. [t1.rs:194](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/t1.rs:194) · [t1.rs:232](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/t1.rs:232) · [wallet-trust.md:402](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/wallet-trust.md:402) · [wallet-trust.md:615](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/wallet-trust.md:615) · [decision 0030:10](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0030-s4-measurements.md:10)

5. **Low — The saved-proof row loses the receipt-size qualifications.** The longest-branch fix holds. Nine BMT siblings give 1,619 B with 28 MMR digests and 2,067 B with 42, using the 249-byte header. The adjacent saved-proof row gives 2.1 KB as an unqualified upper end, although a longer header or older anchor can exceed it. Carry the header and anchor assumptions into the saved-proof row. [receipt.rs:39](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/receipt.rs:39) · [wallet-trust.md:612](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/wallet-trust.md:612)

6. **Low — The published pruned section count conflicts, and the replay explanation is too broad.** The PR 5 entry says 40 sections, while Limits and F4 say 39 sections and 78 files. Use the rerun’s partition breakdown consistently and label the MiB totals as logical file lengths. F5 also attributes the timing difference to replay of the whole log, while Commonware rebuilds the snapshot from the inactivity floor. Publish the observed open-time difference without assigning it to a specific part of open. [million.rs:44](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:44) · [storage.md:106](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:106) · [STATUS.md:502](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:502) · [STATUS.md:552](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:552)

The Limits introduction now scopes the timing evidence to serial state-proof builds. Ordinary CI skips the ignored tests, and nightly explicitly excludes `measure::`, including the child. `git diff --check` passed. I checked the fixture arithmetic and the tmpfs eviction behaviour, but did not rerun the ignored benchmarks or independently verify the reported timing and RSS values.
## Round 2: responses

No High. Mediums 1 and 2 changed the measurement, so they were fixed and the measurement re-run. Round 3 checks the fixes. The owner decided on 2026-12-12 that the in-RAM run is the result, and that drive runs are observations on one consumer SSD, which degrades under sustained writes, not a pass bar. So there is no rested-drive rerun.

1. **Cold samples, fixed.**
   - On a drive, `evict` syncs and drops the files up to three times, until `fincore` finds none of them cached. Otherwise the run fails, so no sample is taken with a resident page.
   - The cold series is labelled "page-cache cold, QMDB open".
   - tmpfs is detected with `stat --file-system` and runs in RAM mode. Each restart reports its resident bytes, there is no cold series, and the result labels say "in RAM".
   - Rule 4 and decision 0030 now name the in-RAM run as the result, and STATUS labels the drive figures.
2. **The growth run, fixed.**
   - The phases are now: proofs (read-only), then growth on the pruned state, then the near-cap batch in its own child. So the growth baseline no longer includes the batch's key records.
   - `ordinary` divides by the updates it actually made: 14,998, since two blocks each sampled one key twice. The result is still 911 B per update, all of it in the state log.
3. **The near-cap batch, fixed.** The fixture is now called a near-cap batch: G1's largest change and receipt counts, with as many new key records as fit the entry cap (2,095,843 of 2,097,152 B). Its header's roots are filler, and its figures are scoped to state staging and application (44.5 ms and 135 MiB in RAM).
4. **T1's wording, fixed.** Wallet-trust's test-plan introduction, the Sizes row, rule 2 and decision 0030 now say:
   - the bytes are summed in-process from signed fixtures, with the checks that are actually made;
   - the socket count and handoff verification are M3's;
   - the 7-epoch fixture is a byte budget beyond C3's 153-hour window that bounds T1;
   - the 1 MB bar applies to the balance and to the absence, each.
5. **The saved-proof row, fixed.** It carries the 249-byte header and the anchor below 2²² blocks.
6. **Counts and replay, fixed.**
   - Every place now gives 40 sections (80 files) once pruned, from the reruns' partition breakdown.
   - Sizes are labelled logical file lengths.
   - F5 and the restart figures no longer say which part of opening takes the time.

## Round 3 (verbatim)

**APPROVE WITH FIXES**

1. **Medium (changes benchmark behaviour) — RAM mode can accept a run that used swap.** `stat` identifies tmpfs, and the restart prints resident KiB before timing. Linux can swap tmpfs pages, so the filesystem type alone does not establish that the restart, proof, or batch timings came entirely from RAM. Require a tmpfs mount with swap disabled for the authoritative run, check that `stat` succeeded, and retain the residency report. [million.rs:120](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:120) · [decision 0030:20](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0030-s4-measurements.md:20) · [Linux tmpfs documentation](https://docs.kernel.org/filesystems/tmpfs.html)

2. **Medium (documentation only) — The T1 fixture totals are described as a bound on live T1.** The seven-epoch fixture gives margin for one extra handoff. Its totals use equal-weight minimum quorums, fixed-width headers, sampled proofs, and in-process byte accounting. Describe the numbers as seven-epoch fixture totals, with each proof case under 1 MB at 20 members. The proof reply already contains the latest header and finalization, so list those as part of the reply. [wallet-trust.md:615](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/wallet-trust.md:615) · [decision 0030:15](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0030-s4-measurements.md:15)

3. **Low — STATUS overstates proof verification.** “The wallet verifies every measured proof” includes M-4’s timed samples, which are built and discarded. Limit that claim to the proof-size measurements and T1’s replies. [STATUS.md:483](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:483) · [million.rs:188](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:188)

4. **Low — The run instructions still point to a rested drive and the README still calls the batch the largest block G1 accepts.** Point the M-4 instructions at tmpfs. Describe the batch as QMDB staging and application on the pruned snapshot **after** 100 ordinary blocks. That is the state the batch child actually opens. [million.rs:385](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:385) · [million.rs:415](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:415) · [sim/README.md:31](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/README.md:31)

The drive-mode code requires a zero `fincore` reading before each cold sample. The tmpfs path skips eviction and the cold series. Growth runs before the batch and divides by **14,998** actual updates, which I independently counted. The published RAM figures are consistent with the recorded results, the 40-section count agrees across the docs, and the earlier drive figures are labelled as observations. PR CI skips the ignored tests, and nightly explicitly excludes `measure::`, including the child.

`cargo fmt --all -- --check` and `git diff --check` passed. Timing and RSS values were reviewed against the code and recorded results without rerunning the benchmarks.
## Round 3: responses

No High. Medium 1 changes the measurement, so the run was repeated and round 4 checks the fix.

1. **Swap, fixed.**
   - This machine swaps to zram, which was already full before these runs, with 19 GB of memory available.
   - The run now reads Linux's swap-out counter (`/proc/vmstat` `pswpout`) before building, and fails if it moved by the end. Every phase, the children included, runs inside that window. `stat` must succeed, and each restart still reports its resident bytes.
   - The rerun passed, with no page swapped out: open in 20.9 s as built and 12.8 s pruned, warm proofs at a median of 0.12 ms, and the near-cap batch in 43.3 ms. Its figures replace the earlier run's, which STATUS keeps as a note (28.0 s and 18.1 s, with no swap check, while other work ran).
   - Turning swap off needs root, and the counter answers the same question: did any page leave RAM during the run?
2. **T1's totals, fixed.** Wallet-trust's Sizes row, decision 0030 and STATUS now say:
   - these are seven-epoch fixture totals, with one epoch of margin;
   - the quorums are equal-weight minimum quorums, the headers fixed-width, and the proofs the largest of 100 sampled;
   - the reply carries the latest header and finalization;
   - live T1 is M3's.
3. **Verification claim, fixed.** STATUS limits it to the proofs whose sizes are reported, and to T1's replies.
4. **Instructions and README, fixed.** M-4's comment and ignore reason point at tmpfs. The module doc and the README describe the batch as QMDB staging and application on the pruned state after 100 ordinary blocks.

## Round 4 (verbatim)

**APPROVE WITH FIXES**

1. **Medium (changes benchmark behaviour) — The RAM run can pass after swapping.** The `pswpout` check spans the build and all children, but Linux can swap tmpfs pages through zswap or the zero-page optimization without incrementing that counter. The restart’s cached-byte reading is a snapshot and cannot detect swapping later in the run. Require an empty `/proc/swaps` before starting an authoritative tmpfs run, keep the restart residency report, and qualify the recorded result as “`pswpout` did not increase.” Update the README and decision 0030 to match the enforced condition. [million.rs:132](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:132) · [million.rs:445](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/million.rs:445) · [decision 0030:20](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/decisions/0030-s4-measurements.md:20) · [Linux tmpfs swap path](https://linux.googlesource.com/linux/kernel/git/torvalds/linux/+/abea5c349368a683e40fdc2e745099aaaacc89d7/mm/shmem.c#1714) · [Linux swap accounting](https://linux.googlesource.com/linux/kernel/git/torvalds/linux/+/abea5c349368a683e40fdc2e745099aaaacc89d7/mm/page_io.c#272)
2. **Low — The T1 module still implies a live byte bound.** The Sizes row, test-plan introduction, decision 0030, and STATUS now scope the numbers to signed fixtures. The module still says a six-day-old checkpoint “needs no more.” Replace that sentence with “The fixture includes seven catch-up bundles, one more than the live T1 scenario.” [t1.rs:4](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/sim/src/measure/t1.rs:4)
3. **Low — The Limits introduction scopes all S4 measurements to proof builds.** S4 also measures open time, batch application, RSS, and file growth. Say “S4’s proof-timing measurements cover serial state-proof builds.” Make the same edit in STATUS. [storage.md:84](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/spec/storage.md:84) · [STATUS.md:509](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:509)
4. **Low — F5 generalizes from one before-and-after comparison.** The run measures one committed snapshot opening in **20.9 s** as built and **12.8 s** after pruning. Replace “Restart time grows with the log” with that observation. The planned follow-up can test how open time scales as operations accumulate. [STATUS.md:555](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr5/docs/STATUS.md:555)

The other round-3 fixes hold. STATUS scopes proof verification to the size measurements and T1 replies, and the README describes the batch after 100 ordinary blocks. The children open the intended snapshots. Drive cold samples require zero cached bytes at the check, while tmpfs skips eviction and reports residency at each restart. Growth precedes the batch and divides by **14,998** actual updates. The published RAM figures agree with the recorded results, and the drive figures are labelled as observations. PR CI skips the ignored tests, and nightly excludes `measure::`, including the child.

`git diff --check` and `cargo fmt --all -- --check` passed. I checked the fixture byte arithmetic and update count statically. I did not rerun the benchmarks.
## Round 4: responses

No High.

1. **Swap, partly fixed. The rest is the owner's decision.**
   - **What the run now checks:**
     - Neither `pswpin` nor `pswpout` may move.
     - Every file must be wholly resident (`fincore` RES ≥ SIZE) at the start and end of each phase, in the parent and in each child. A tmpfs page swapped to a device or to zswap leaves the page cache, so it fails this check.
     - The result records whether swap was on.
   - **The rerun passed with swap (zram) on:** open in 20.8 s and 12.6 s, warm proofs at a median of 0.12 ms, and the near-cap batch in 50.4 ms.
   - **What it cannot rule out:** a page swapped out and back in within one phase, through zswap. An empty `/proc/swaps` needs root (`swapoff`).
   - **The choice is the owner's:** accept this result as qualified, or turn swap off for one more run.
2. **The T1 module, fixed:** the fixture includes seven catch-up bundles, one more than the live T1 scenario.
3. **The Limits introduction, fixed:** "S4's proof-timing measurements cover serial state-proof builds", in the spec and in STATUS.
4. **F5's restart line, fixed:** STATUS reports the one snapshot's 20.8 s and 12.6 s, and leaves scaling to the F5 PR.

**Owner, 2026-12-12:** accept the swap-on result as qualified. No swap-off rerun. The rounds end here.
