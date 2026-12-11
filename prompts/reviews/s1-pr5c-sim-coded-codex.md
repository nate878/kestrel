# Codex review: S1 PR 5c, the coded stack, T5/T6 coded parts, T8–T11 (diff mode)

You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware Simplex (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; treat its hard rules as fixed.

**Mode:** diff

**What this change is meant to do:** S1 PR 5c, the last of three simulation pull requests (consensus spec "Test plan"), in two stacked parts. It runs Commonware's real coding marshal under the simulated Simplex engine, with realistically sized dummy payloads and no execution. On that stack it adds T5's block sync (B4), T6's B2 run, T8, T9, T10 and T11, and reports finality, a payment-in-wallet proxy and upload at n = 7 and 13. Everything is measured from outside the engine. Patch 5 is unchanged; no Commonware code changes.

- **Part 1** (`spike/s1-sim-coded`, base `main`):
  - **Payload-generic harness.** The ledger, the vote watcher, the reporter tap and `check_run` become generic over the consensus payload (`ledger::Payload`: the mock digest, or the coded `Commitment` naming its block). M3, D4 and V4/V5 run unchanged on coded runs. B3's per-release check stays for the mock runs. On coded runs it is replaced by `Marshaled`'s durable gate: verify and certify answer only after marshal reports the block durable (`marshal/coding/marshaled.rs` ~984, `gates::resolve`).
  - **Coded node** (`sim/src/coded/`):
    - Simplex with `automaton = relay = Marshaled`, and reporter = mock reporter tap + timing tap + `Marshaled`;
    - CW's marshal `Actor` with the `Coding` variant, its p2p resolver on a backfill channel, and `shards::Engine` on a shard channel;
    - wired as CW's own `CodingHarness::setup_validator_with`;
    - `ConstantProvider`, `FixedEpocher` with one epoch, and `coding_config_for_participants` (f + 1 data shards).
  - **Dummy application** (`app.rs`, `block.rs`):
    - blocks are a header plus `payments × 2,600` zero bytes, capped at 300;
    - the leader proposes no sooner than 250 ms (loaded) or 2 s (idle) after its parent was built;
    - a block carries every payment that arrived since its parent (300/s, evenly spaced);
    - verify checks the payment count chain.
  - **Meter** (`meter.rs`): bytes counted at each node's senders (message bytes × recipients the network accepted), the harness's build timestamps, each node's finalization report, and marshal's delivery to the application.
  - **Runs** (`t10_t11_measure.rs`), at n = 7 and 13:
    - loaded healthy;
    - idle healthy, with the leader timeout raised past the 2 s pacing;
    - loaded on T8's lossy links (5% loss, 100–200 ms extra jitter);
    - loaded with f members cut for the middle third of the window, then reconnected;
    - loaded with one validator powered off, with CW's leader-skip policy on and off;
    - loaded with every payment carrying its sender's keys: 3,950 bytes, against the design's 2,600, whose keys travel only in an account's first outgoing transaction. The payment size is a block field;
    - nightly only: loss-only and jitter-only runs that split T8's cost.

    Healthy 2.6 KB runs fail on the design's bars. `commonware-coding` joins the sim's dev-dependencies, at the same pinned version, already in the lock.
- **Part 2** (`spike/s1-sim-coded-2`, base part 1):
  - **`gate.rs`**: per-node sender filters. One drops the node's shard relays: CW's shard engine relays a validated shard with `Recipients::All` and disperses with `Recipients::One`. The other drops its backfill channel.
  - **Coded kill and restart** from storage.
  - **T5 coded**: a member 30 s late receives every earlier finalized block through marshal, then finalizes new blocks and votes.
  - **T6 B2**:
    - drop every member's relays and backfill;
    - the first block built after that is notarized, then its leader is killed;
    - every other member nullifies the view, none certifies it, and it is never finalized;
    - the chain resumes.
    - Red check: without the drops the view is not nullified.
  - **T9**: one member at 5 Mbps each way, flooded with junk on its shard channel by a Byzantine member that runs no node; the same run without the flood is the control.

Check especially:
- **The measurements are what they claim.**
  - Block finality runs from the harness's build timestamp to each validator's `Activity::Finalization`.
  - The payment proxy runs from arrival to marshal's `Update::Block` at each validator, which leaves out the wallet's hops.
  - Upload counts bytes handed to the network, not bytes on the wire. The sim's bandwidth cap queues the rest, which matters for the 5 Mbps member.

  Is anything double-counted or missed, for example the leader's own shard or `Recipients::All` copies? Is the window (built in `[from, to)`, 10 s tail) sound?
- **The powered-off and keys runs.** The member is killed as the window opens, so with skip on, its first views still wait out the 10 s skip timeout. Does that skew the skip-on figures? Is 3,950 bytes the right worst-case wire size, against the design's "Account state" and "Transaction format"?
- **The coded wiring is CW's.** Does any config differ from CW's coding harness in a way that changes the results: mailbox sizes, `records`, `peer_buffer_size`, `max_pending_acks`, view retention? Is one epoch with `FixedEpocher(2^40)` and `Epoch::zero()` sound?
- **B3 on coded runs.** Is `Marshaled`'s durable gate the right evidence in place of the ledger's release check? Should the coded runs also check that each finalized block is in each honest member's archive?
- **T6 B2 is the spec's case.** The spec says "kill a notarized block's honest shard holders before relaying". The run instead drops relays and whole-block service at every member and kills only the leader. Is that faithful? Can any path rebuild or fetch the block: the leader's restart serving it later, or certification after the nullification?
- **T9's bounds.** "At most one timeout" is checked as: the gap between consecutive finalizations at the members other than the slow one is at most the certification timeout plus 1 s. "Votes keep flowing" is checked as: the slow member voted in at least one view with a block. Are these honest readings of the T9 row?
- **Deviations listed in the pull requests:**
  - T10's unpatched-broadcast comparison is not run;
  - T7 is not here: it needs an epoch driver, which waits for the owner;
  - idle pacing needs a leader timeout over 2 s;
  - the 5 Mbps member cannot keep up at 300 payments/s.

**Attached:**
- `CLAUDE.md`, `sim/README.md`
- the spec pages this touches: `docs/spec/consensus.md`: B1–B4, the T5, T6 and T8–T11 rows, and O-C6
- the diffs: `git diff main...spike/s1-sim-coded` and `git diff spike/s1-sim-coded...spike/s1-sim-coded-2`
- the results tables from the two pull request descriptions

## Check

1. **Correctness against the spec.** In diff mode, does the code do exactly what the spec says, no more and no less? In spec mode, is every rule precise, testable and complete?
2. **Safety.** Does anything weaken a hard rule in `CLAUDE.md`? Pay most attention to:
   - signing durability;
   - quorum;
   - finalizing only executed and stored blocks;
   - signature formats;
   - determinism;
   - corruption handling;
   - bounds on network input.
3. **Failure paths.** Check crash at each write, malformed input, timeouts, resource exhaustion, and differences between Linux and Windows.
4. **Tests.** Does every safety rule touched have a failing-first test, vector or model case? Is anything untested that should be?
5. **Simplicity.** Is anything more complex than it needs to be, or duplicated, or abstracted without two real uses?

## Rules

- Verify against the attached files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not suggest protocols that need n ≥ 5f+1.
- Do not reopen settled design decisions unless they break a hard rule.

## Output

Keep it under about 800 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity | file:line or spec rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
4. Anything to simplify: one line each.
