# 0030: S4's measurements: T1 from signed fixtures, memory in a fresh process

Date: 2026-12-12
Status: accepted

## Context
S4's pass bar asks for T1's bytes at 7 and 19 validators live and at 20 from signed fixtures. Live T1 needs six epoch changes, which wait for the node's epoch driver. It also needs the wallet's checkpoint adoption and handoff verification, which decision 0025 puts in M3. No checkpoint or committee-record code exists yet. The owner also asked S4 to measure QMDB's memory at about 10⁶ accounts, so S4 answers whether a node needs 8 or 16 GB (2026-12-12).

## Decision
- **T1 (owner, 2026-12-12):** S4 counts T1's bytes at 7, 19 and 20 members from fixtures, itemised as wallet-trust's Sizes table does.
  - The finalizations are signed by a quorum and accepted by the wallet's weighted verifier.
  - The checkpoint carries a real SLH-DSA signature, which is verified.
  - Headers and committee records are built to their layouts.
  - The proof is the largest of 100 measured at 10⁶ accounts, in its reply frame.
  - Live T1, at 7 and 19 with epoch changes, comes with handoff verification in M3.
- **Where:** every measurement is an ignored test in `sim/src/measure/`, on CW's tokio runtime over real files, since the deterministic runtime keeps its disk on the heap. `sim` already holds the consensus, execution and wallet crates, so no crate gains a dependency. The nightly run excludes them.
- **Memory:** resident memory (Linux `VmRSS`, and `VmHWM` reset between phases), not requested heap. The build runs in the test's process. Each restart, the proofs and the largest block G1 accepts run in a child process of the same test binary, so nothing the build freed and the allocator kept is counted.
- **Proof build time:** 100 proofs of each kind, each built after the state's files are synced and dropped from the page cache (GNU dd's `nocache`), with `fincore` confirming none is left cached; then 1,000 warm. Each restart opens from an evicted page cache too.
- **10⁷ accounts (owner, 2026-12-12):** not measured. No pass bar needs it, and both record shapes would write about 90 GB to the benchmark drive.
- **Profile:** the dev profile. `sim` cannot build in release (the hedged-vote fixture refuses it), and every dependency, QMDB included, is at opt-level 2 there.

## Alternatives considered
- Minimal checkpoint and committee-record encoders now: more S4 code, and the formats would be reviewed again in M3.
- Deferring T1 to M3: S4's 1 MB bar would go unmeasured until then.
- Requested heap through a counting allocator: exact, but it misses what the allocator keeps, which is what the 8-or-16-GB question needs. And `sim` has no counting allocator.

## Consequences
- S4's byte targets are measured without M3's wallet code. M3 repeats T1 live, and a difference from these numbers is a finding.
- The numbers are QMDB's alone. M1 measures the whole node.
