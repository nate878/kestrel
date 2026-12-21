# Codex review: S4 PR 3d, the node's proof service

This is a code review of my own project, Kestrel: a small proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; please treat its hard rules as fixed.

**Mode:** spec and diff, round 1.

**What this change does:** the fourth part of S4 PR 3 (proof serving). `kestrel-node` gains `proofs`, which answers proof requests from the store's copied inputs (storage spec P1–P6).

- **`Ingress`** (P2, P3). It holds no store: only the published-tip handle and a sender into the job queue.
  - `admit_frame(len)` drops a frame over 128 bytes, then applies one Commonware rate limiter (200 a second) shared by all peers.
  - `admit(request, b)` answers `expired` for a receipt height outside [b, tip], or queues the job (64 slots) and answers `busy` when the queue is full.
- **`Service`** (P3–P6). Two builder tasks, spawned through the runtime. For each job, a builder:
  - answers `busy` if the job is past its 2 s deadline;
  - copies the job's inputs out of the store in one read, under the store's read lock;
  - builds the proof in the wallet's format;
  - verifies the proof with the wallet's own decoder and verifier against the header it will be sent with.

  A failed check or an oversized response sends nothing and disables proof serving on that node: it logs a loud alarm, answers every later request (and every job already queued) `busy`, and keeps validating (owner's decision, so a deterministic proof bug cannot stop every validator at once). A store error while reading inputs stops the service with `Halt`. A builder panic reaches the runtime's root, so the process exits.
- **The store** is shared as `Arc<AsyncRwLock<Option<Store>>>`: a commit takes it out and puts it back under the write lock.
- **Typed requests:** requests and replies are Rust types for now. The frame format has its own spec, drafted in parallel, and decoding comes after it is approved. The transport (Commonware's authenticated p2p) waits on S3.
- **Test fixtures:** `kestrel-execution` exports its store fixtures under a `test-utils` feature, so the node's tests can build real stores.

**Commits** on `s4/proof-service` (#35 is merged; diff: `git diff main...s4/proof-service`):
- `425b4e6` (**tests first**): the API as stubs, with all 12 new tests failing;
- `2ed1e2a`: the implementation, the spec (P3, P5, P6 and the Changelog), the READMEs and STATUS. One test was strengthened after the red commit: the self-check tests now alter a receipt byte that the encoder does not refuse first.
- then the owner's change to P5 (spec commit, a red commit for `self_check_failure_disables_proof_service`, and the implementation).

**Attached:**
- `CLAUDE.md`, `crates/node/README.md`, `crates/execution/README.md`
- `docs/spec/storage.md` (Limits, P1–P6, Failure handling, Changelog)
- `docs/spec/wallet-trust.md` (State proof, Receipt proof, S1, S2, H1, B1)
- the diff

## Decisions already made (please don't reopen)

1. The store-side inputs and their `Expired` cases (PR 3c, merged).
2. Typed requests in this PR; frames in their own spec.
3. The Limits table's values.
4. The store shared behind an async read-write lock, and a failed self-check disabling proof serving rather than stopping the node (owner).

## Questions for the review

1. **No lookup before admission.** Can anything in `Ingress` reach the store, or wait on it? Is the `expired` check made only against values held in memory?
2. **Bounded work.** Are the queue, the two builders and the deadline enforced as P3 says? Could anything grow without bound, such as answer channels, retries or waiting tasks?
3. **Lock use.** Is the read lock held only for the one input read, and never while building or verifying? Can a commit starve proof jobs, or proof jobs starve commits, in a way that matters?
4. **Self-check.** Does `build` check each proof exactly as the wallet will, including kind 1's `mmr_leaves` and anchor digest?
5. **Disabling and stopping.** After a failed check, can any proof still be sent, by a builder already past the flag, or by a job queued earlier? Does a `Halt` reliably stop the service? Does a builder panic reliably reach the process with Commonware's default `catch_panics = false`?
6. **The `test-utils` feature.** Is it confined to tests (dev-dependencies only)? Is the receipt-fixture change, which adds the version byte, safe for the existing vectors?
7. **Simplicity.** Is any part larger than it needs to be?

## Guidelines

- Check claims against the attached files and the pinned Commonware source.
- Mark anything you could not check as "unverified".
- Please don't suggest protocols that need n ≥ 5f+1.
- Please don't reopen settled decisions unless one conflicts with a hard rule.

## Output

About 800 words at most.

1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Possible simplifications: one line each.
