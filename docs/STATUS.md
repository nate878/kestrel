# Status

**Milestone:** M1, local devnet (owner approved the goal on 2026-12-12, decision 0033): every component on one PC under Commonware's deterministic simulation, ending with the design's one local-devnet script (real node processes on loopback, test keys only). The spikes before M1 are done: S4 (#45–#48) and S5 part 1 (#49) are merged. The rest of S5 runs once the devnet runs (decision 0028).

**Next step:** the owner's review and merges of M1 PR 8, state sync (decision 0033 item 8; plan `docs/superpowers/plans/2026-12-15-m1-pr8-state-sync.md`; decision 0053, D-1 to D-11). Merge #102 (the plan and 0053), then #104 (8b, now based on `main`), then #105 (8c, stacked on #104). Each later branch takes the earlier merge from `main` by a merge.
- **8a (#103): merged 2026-12-15.**
  - A state request is served only at a size in the state sizes record. Storage format is now version 4.
  - Two narrow Codex checks verified the round-3 fixes.
  - A CW issue is drafted, not filed: `docs/research/cw-qmdb-serve-not-held-issue.md`.
- **8b (#104): built; its 3 Codex rounds are used.**
  - The state sync runs from one offer over the resolver (D-1). The offer proves its own size (D-8).
  - The fetch window checks every candidate's proof.
  - `Begin::Sync` takes X from an offer whose finalization verifies (D-5).
  - After rule 3, the owner replaced the progress deadline with one 30-minute total limit per syncing start (D-10). A narrow check verified the deletion; its one gap, the timer start, is fixed.
  - Findings: `prompts/reviews/m1-pr8b-codex-findings.md`.
- **8c (#105): the sim and the storage-level cases.** Its single Codex round approved with fixes: 5 Mediums, all fixed and not re-reviewed (`prompts/reviews/m1-pr8c-codex-findings.md`). Sim 84/84, run alone.
  - `m1_state_sync`: the young chain; the restarts; the maximum-size reply; an offer naming another block; and, nightly, the 30-minute limit.
  - `m1_flooded_peer` floods the sync channel.
  - The pruned-floor cases are storage tests (D-11).
- **Open, for the owner:**
  - **A restart after the 30-minute limit refetches the whole state range** (measured: 18,257 of 18,257 operations). Y1.5 keeps only durable journal sections, and a production section is 2¹⁶ operations. A restart toward a newer X also discards the held backfill. So "resume from what is stored" holds only for durable sections and a same-X restart.
  - **The stored-entry half of "a finalization naming another block" is proven at the store level only** (`wal_entry_kinds_decode_strictly`), not in the sim.
- **Malformed votes in `m1_flooded_peer`:** cause found. Member 3's sync flood of 1 MiB frames (about 200 Mbit/s) exceeded its 50 Mbit/s simulated uplink, so its later malformed votes arrived after the test ended. The flood now sends one limit-size frame in eight (about 25 Mbit/s), and the votes go only in its second half, because a block cuts every channel. Blocking behaviour is unchanged.
- **CW release check (decision 0033):** #6030 and #6031 merged on 2026-12-09, but the latest Commonware release is still v2026.11.0 (2026-11-20). S3 stays parked, and PR 9 waits for that release.

**PR 7 is done:** #99, #100 and #101 merged on 2026-12-15 (decision 0052). Open for M2: admitting arbitrary wallets (decision 0052). Open from 6g, blocking PR 9: provisioning a signer record before genesis exists (decision 0051). S3 stays parked until a Commonware release contains #6030 and #6031; the devnet script (PR 9) waits for it, and 0033 asks for a report on it when PR 8 merges.

- **7b (2026-12-15; plan Tasks 5–6; decision 0052, D-3):** clients in the sim (branch `m1/pr7b-client-sim`, worktree `~/kestrel-wt/pr7b`, build dir `~/kestrel/target/wt-pr7b`).
  - **Ingress network** (`sim/src/coded/ingress.rs`): a second simulated network for the transaction and proof channels, among the members and four clients; the consensus network tracks only the members. The load sends from client 0 over the transaction channel, and `Coded::submit` from client 1.
  - **Ingress model** (owner, #101): each member's ingress download is capped at the home 300 Mbps; the load's client is uncapped (it stands in for every wallet). Neither side was the throttle Codex's round found: once any cap is set on a CW simulated network, its transmitter keeps each pair FIFO, and the profile's independent 10 ms per-frame jitter then holds each frame back by about σ/√π ≈ 5.6 ms, about 177 frames a second per pair (measured 175 of 300; with a cap entry of no limits, as low). Client links therefore carry the profile's latency and loss without per-frame jitter; every frame arrives. Member-side ingress at 300 payments a second: about 803,000 bytes a second (2,678 bytes a frame; 6.4 Mbps, 2.1% of the cap).
  - **Scenarios:** `m1_client_cannot_vote` (with its control: tracked on the consensus network, the client is blocked), `m1_flooded_peer`, `m1_replace_by_nonce` (fails with BP2's arrival order: the original commits), `m1_proof_round_trip`.
  - **`run.rs`** is split (owner): the report is in `report.rs` and the end-of-run checks in `checks.rs`; 445 lines left.
  - **T10 at n = 7, before (7a) → after (7b, capped ingress):** loaded healthy: finality p50 270 → 268 ms, payment p50 389 → 435 ms (the client's link now counts), payments 5,790 → 5,793. Half first sends: payment p50 508 → 438 ms. Loaded lossy (T8): 1,376 → 1,634 ms (lost client frames are not retransmitted). 1/3 cut: 493 → 570 ms. All bars pass (975 s).
  - **PR suite:** 80 tests (76 + the four new), run once, alone, on #101's final head (result in #101).
  - **Codex** (`prompts/reviews/m1-pr7b-codex-findings.md`, 1 round): reject, for T10's regression (fixed, above); three test Mediums tightened, one answered.
- **7a (2026-12-15; plan Tasks 1–4; decision 0052):** the client channels in the node.
  - `node::clients`: the transaction task (`Admission::receive` per frame), the verifier (1 ms while work waits on the budget, 10 ms idle; the sim's own verify task is deleted), the proof builders and the proof task (marshal's stored finalization in each bundle, `busy` without one; at most 67 answers awaited).
  - `reply_frame` is async and refuses a finalization that does not name its anchor (P5). BP2 offers a sender's same-nonce transactions by tip per byte (D-2). C2 is per network: 211,556,352 bytes.
  - **For the owner, D-4 (withdrawn):** 7a first held proof replies over a client's quota instead of letting CW drop them. Codex found a Medium (round 1), then a High (round 2: unbounded retries) in that mechanism, so it was deleted: replies over quota are dropped, as CW's resolver drops its own. A client with several requests outstanding at a slow node loses all but one answer per quota tick and retries (decision 0052, D-4).
  - **Codex** (`prompts/reviews/m1-pr7a-codex-findings.md`): round 1 approve with fixes (two Mediums fixed); round 2 reject (D-4's High, fixed by deletion; a Medium fixed: a reply's frame, marshal's lookup included, is assembled inside the bounded set of awaited answers). Round 3: approve with fixes, no High; its Medium is documented. Owner (2026-12-15): D-4 approved; at saturation the proof task keeps dropping (no `busy`), since CW's `deliver` never waits on a full mailbox, so the transaction channel is not held back (decision 0052).
  - **Sim:** `Coded::check` now settles first (as `finish` did since 6g): `m1_finalize_after_execution` hit 6g's M3 race (a finalized block not yet delivered) after the verifier's timing changed. PR suite 76 of 76, 350 s. Members register the client channels on the run's one network until 7b.
  - `sim/src/coded/run.rs` changed only by that `check` signature; the split comes with 7b, which changes it for the ingress network.
- **6g (2026-12-14; plan Task 9; decision 0051, for the owner):** every coded member votes through its signer record.
  - **Wiring:** provisioning writes the member's committee key with K6's own write (`node::provision_record`; the key's bytes are queued in `Member::draw`). Each start runs `start` as a voter, and the engine gets K1's key. A start that stops is reported (`Coded::try_start`), not a panic.
  - **Crash points (D-1):** `coded/crash.rs`, in the member's namespace: the n-th durable operation on partition `signer` (a `SYNC` write or a `sync`, one per `Metadata` sync) halts the member before or after it, keeping the copy's writes in flight for P1's tears. No hook in `kestrel-signer` (the plan had one under a test feature).
  - **Scenarios (`m1_signer.rs`, n = 4):** `binding_written_after_first_vote`, `journaled_vote_then_lost_journal_retires` (decision 0046's sequence through the engine; fails with K1 step 6 disabled: the key starts again), `k1_step6_interrupted_at_each_sync`, `damaged_journal_stays_stopped`, `retire_on_missing_partition`, `voter_panic_stops_the_node`, `retire_on_lost_signer_record_after_voting` (fails with the copy check disabled).
  - **P1 (`s5_power_loss_at_record_flush_points`, 24 runs, about 100 s):** before (each tear) and after both syncs of K3, K5 and K6. The record always comes back as before or after the write: K3 votes; K5 stays retired; K6 stops with `Missing` until its first sync landed (provisioning is redone, then it votes).
  - **6c's deferred tests:** the two above, and `record_write_failure_stops_the_node` and `store_failure_stops_the_node` (`kestrel-node`). The prune case is proved by a failed delivery on the same store path: a prune writes nothing before 2^18 committed heights (D-3).
  - **Owner's decisions (2026-12-14, decision 0051):**
    - crash points in the sim's storage layer: approved;
    - the prune case proved by a failed delivery: approved, being the same store-request error path (checked: `Worker::serve` propagates both with `?` to `StoreTask::ask`'s `Fatal`);
    - `kestrel-signer` as a sim dev-dependency: approved.
  - **Open, blocks PR 9:** K6 binds the chain ID, which is the hash of a genesis that names the keys, so `kestrel devnet init` cannot provision records before genesis. Owner's preferred direction, to be specified in PR 9's plan and not built now: provisioning generates the key inside the record as "unbound" and exports only the public key; one later write binds the chain ID once genesis exists. The signer refuses to sign while the key is unbound, and the private key never leaves the record. The same flow serves the devnet and real validators at M5. No "import a given key" API. This needs a signer spec change (record states, K1) with the owner's approval.
  - **PR suite:** `cargo nextest run -p kestrel-sim` after Codex round 1's fixes: 76 passed, 351 s. In the first run (75 of 76), the failure `t6_b2_control_rebuilds_and_finalizes`, was a latent race in the scenario, not the signer: its kill was polled every 100 ms after the first notarization, so the leader stored the finalized block before the kill landed (stored 10,578 ms, restarted 10,623 ms). The poll is now 1 ms, the bar is unchanged, and all three T6 B2 runs pass.
  - **Codex round 1** (`prompts/reviews/m1-pr6g-codex-findings.md`): approve with fixes, no High. Two Mediums fixed (tests only). Finding 1: K1 step 6 is now checked before the engine runs. Finding 2: P1 checks the cut record before K1, adds a resize-landed tear for K5, and cuts right at the halt. Two Lows answered or documented. No round 2: no High and no behaviour change. While fixing finding 1, a check race in `Coded::finish` was found and fixed (`settle`: M3 waits, at most 5 s, until every finalized block has been delivered somewhere).
  - **`sim/src/coded/run.rs`** is 702 lines (627 before 6g), over the 500-line guide. Owner: leave it, and split it only if a later PR touches it.

- **Slow rejoin (2026-12-14; `docs/research/slow-rejoin-findings.md`; for the owner):**
  - **The cause is Kestrel's Patch 3, not Commonware's.**
    - A member that starts after its view's leader voted can't verify that view's votes, since CW's batcher waits for the leader's proposal.
    - Stock CW recovers through peers' certificate broadcast, which L1 removed. L3 asks only on the nullify retry, about 3 s in.
    - It then lands one view behind its peers, in a view whose leader's vote it dropped, and waits again.
    - In the runs where a late member (0.2–10 s) missed its first view's leader vote, it first voted 3.6–6.6 s after its start (the findings' table gives the seeds). The 6e observation (silent until view 55) is probably the same cycle repeated: an inference, as its trace was not rerun.
  - **New scenario `m1_staggered_start`:** 0–500 ms apart and one 20 ms late all join within 0.6 s; one 400 ms late votes at 3.6 s. Joins are timed from each member's actual launch. No bar was changed. Its bar is only that every member votes and finalizes.
  - **Decided (owner, 2026-12-14): option 1, L3 asks from the first timeout** (decision 0049, #93). The 400 ms-late member now votes at 1.52 s; the bar is 3 s.
  - **L3's rationale is corrected** in #93.
  - **The 72 s draft:** do not file (marked). Its 3.4 s per view was one L3 cycle per view on the stand-in application.
  - **Restart during a stall, explained (decision 0050):** BV2's 10 s-behind bound kept the restarted member's certification of its replayed view pending forever (confirmed by run); the bound is dropped. The member then moves one view per L3 cycle (about 1.3 s), slower than the others (about 2.2 views a second), so it catches up only when the stall ends: accepted for M1 (owner), with a 6f scenario for the case that matters.
- **6f, the owner's scenario (2026-12-14; `m1_withheld_finality_resumes`, seed `0xf1`):**
  - **Setup:** n = 7, idle, decision 0042's costs. From 20 s, members 1 and 2 (f = 2) withhold their finalize votes (`Votes::withhold_finalizes`, the new per-member filter); the five honest members still finalize. Member 6 is killed at 25 s, which stalls the honest members' finality, and restarted 12 s later.
  - **Bar (owner, revised after the first run):** finality resumes within 30 s of the restart (about twice the measured 17.4 s), after a finalize vote from member 6. The property: after an outage beyond the fault model (f withholding plus one honest member down), finality resumes on its own, with nothing growing without bound. The owner's first bar (10 s, before member 6 reaches the others' view) was dropped; option 2 is not taken.
  - **Why recovery waits for the live view:** member 6 enters each old view through an L3 reply, cannot verify its votes (decision 0049's trap), and nullifies at the 1 s leader timeout, before L3 brings the view's notarization. A nullify in a view forbids a finalize vote there (Simplex's vote safety, pinned CW `simplex/actors/voter/state.rs:785-796`, `round.rs:783-790`). So its certifications of old views (77–81, each 0.3–0.4 s after its nullify) never became finalize votes; its first was in view 140, member 0's view then.
  - **Negative control:** with L3's stalled ask disabled, member 6 stays in view 76 and finality does not resume within 30 s. BV2's old lower bound is not this scenario's rule (restored, finality resumed in 14.7 s).
  - **Also seen:** the withholding members finalize locally (their own vote plus four honest ones), so the stall is the honest members'.
- **For PR 7/9 (owner, 2026-12-14):** transaction expiry under decision 0050 is accepted: nonces stop replays, and expiry is a convenience. The wallet replaces an unconfirmed payment by sending another with the same nonce.
- **6f (2026-12-14; PR #96; plan Task 8):** the eight M1 scenarios on the real node, each run once with its rule disabled (controls table in #96).
  - **PR suite:** `m1_withheld_finality_resumes`, `m1_transfers_finalize`, `m1_committee_clock_jump`, `m1_kill_and_committee_restart`, `m1_finalize_after_execution`, `m1_restart_after_repaired_commit`. `cargo nextest run -p kestrel-sim`: 67 passed, 364 s.
  - **Nightly:** `m1_restart_with_empty_cache` (owner), `m1_catch_up`.
  - **`m1_catch_up`:**
    - V2's edge is found by timestamp.
    - Three runs of one build at seed `0xca` were identical (audit `4cf307f6` / `87721639`).
    - The control's earlier "gap" was the control: a member whose build's walk reached the header the short index dropped stopped as corrupt. The scenario now fails at once on any member stop.
    - It peaks at about 10.6 GB (26 min): run it alone.
  - **`ns::Hold`** (sim only): holds a member's `marshal-*` syncs; `start_sync` returns a waiting handle, so marshal's actor runs on.
  - **`m1_finalize_after_execution`:** with syncs held, no finalize vote for a view certified in the hold. Control: CW's durability wait skipped, and a finalize vote goes out 19 ms into the hold.
  - **`m1_restart_after_repaired_commit`:** a finalizations archive rolled back to an earlier synced copy (a torn sync's state; an in-process kill keeps unsynced writes). Its control only proves the state is reached.
  - **Process (owner):** memory-heavy sim jobs run one at a time, never alongside the PR suite (an OOM kill on 2026-12-14).
- **6e (2026-12-14; decision 0048, for the owner's review):** the sim's coded runs drive the real node.
  - **Wiring:** each member runs `start` on its own provisioned store, in its own storage namespace (`sim/src/coded/ns.rs`, partition names prefixed `m<i>-`), then `engine` on the five channels registered with `channels::quota`. Members run without a signer record (key straight to the engine; the signer is 6g's), and `start_all` releases every member at one instant.
  - **Load:** real signed transfers (`sim/src/load.rs`, D-5): 64 accounts, 300 a second, one at a time until an account's keys commit.
  - **Deleted:** the six stand-in files (`app`, `block`, `certify`, `certify_tests`, `exec`, `exec_tests`) and the sim's marshal archives (`store.rs`). `sim/src` went from 11,734 lines of Rust at `c795fc2` to 11,558.
  - **Node hooks (`test-utils` only):** the store's `Charge` now takes `Work { executed, committed }`, so a commit from the cache is charged too (35 ms). A new engine `tap` gives the sim Simplex's reports and marshal's deliveries.
  - **Checks:**
    - `m1_stall_recover` pays decision 0042's costs and adds F6 against the real proposer (K = 256) and the deadline-miss bars. The members that stayed up had no miss in the first full run.
    - `coded_smoke` and T10's healthy runs assert no own vote refused at the vote sender's rate limit; none was.
  - **First figures (n = 7, loaded healthy, 20 s):** finality p50 269 ms, p99 304 ms; payment proxy p50 386 ms; upload max 13.9 Mbps.
  - **For the owner:**
    - `governor` (already in the lock) becomes a sim dev-dependency.
    - T10's "keys every transfer" run is now "half first sends": genesis admits at most 512 accounts, and only an account's first send carries its keys.
    - Two scenario bars were adjusted for the real node:
      - T6 B2: a member killed while its view finalized need only store the block, not report the finalization.
      - `m1_stall_recover`: the restarted member's window also covers certifications in flight within 1.5 s of its kill.
    - **The deadline-miss proxy** (Codex 6e finding 1): exact deadline misses need the voter's view entry and certification outcome, which CW journals but does not report. Getting them takes a hook in the vendored voter, or a probe reading the voter's journal; until then, the finalize-vote proxy stays.
- **Slow-rejoin handoff (owner, #91 item (a); its own small PR after #91, before 6f is done):**
  - **What was seen:** in 6e's idle T10 run, with members started one after another (about 20 ms each), member 5 entered view 1 at about 221 ms, after view 1's notarize votes and shards had been sent. It nullified view 1 at its 1 s leader timeout, then sent no vote until view 55, about 14.6 s in. It reported certificates for view 11 at 3.3 s and view 39 at 11.0 s, and nullified view 40 at 12.0 s. Its leader views were nullified by the others.
  - **To do:**
    1. Restore staggered starts in a dedicated scenario: members start 0–500 ms apart, plus one 20 ms late. Measure each member's time from start to its first vote and its first finalization.
    2. Find why a late member takes about 11 s to vote. Compare with the known 72 s restarted-member lag (`docs/research/cw-restart-catch-up-in-stall-issue.md`).
    3. If the cause is Commonware's, record it in that draft. If it is Kestrel's (for example the AP5 walk, BV2's window or the pause), fix it test-first.
    4. Report the findings before changing any bar.
  - **Leads:**
    - a missed proposal's ancestry fetch (marshal's resolver, 1 s timeout, 250 ms retry);
    - the 20 ms start cost itself (`start::start` takes simulated time);
    - whether view 1's finalize votes, sent after member 5's channels were registered, reached its batcher.
  - **Tooling:** `start_all` releases members together (`Coded::start_all`, a shared `go` signal). A staggered start launches each member with its own signal. The trace above came from a throwaway test (not committed) that printed, per view, `Votes::sent` for each kind and `Votes::ended_at` for members 0 and 5.
- **Process:** before any push, check the PR's state (`gh pr view`); never push to a merged PR's branch. Watch Codex by its PID.
- **6d (#90, merged 2026-12-14):** `engine`, `archives` and `channels` (decision 0047). The owner approved AP6's new marshal start (`Start::Floor` at or below committed − 4; genesis only for a fresh node), accepted CW's disk-error panics as "stops the node", bounded marshal's archives (prunable, pruned on the store's schedule) and set the votes burst to 3. Codex: 3 rounds (`prompts/reviews/m1-pr6d-codex-findings.md`).
- **6e–6g requirements added to the plan:** each sim member through `start` in its own storage namespace, channels registered with `channels::quota` (6e); 6c's three deferred tests (6g step 1b).
- **For 6e and 6g:** the signer record's partition is the fixed `signer`, the voter's `voter-<chain>-0` and marshal's `marshal-*`. Sim members that share one deterministic runtime's storage need their own namespace before the sim runs voters through `start`.
- **Process:** before any push, check the PR's state (`gh pr view`); never push to a merged PR's branch. Watch Codex by its PID.

## Done

- 2026-12-08: design approved (`docs/design/kestrel-testnet-plan.md`) after reviews by Codex (twice), Gemini and ChatGPT (twice). The final verdict was GO for specs and spikes.
- 2026-12-08: repository setup (branch `setup/workspace`): the Cargo workspace with nine empty crates, Rust 1.100.1 and edition 2024, cargo-fuzz layout, cargo-deny, cargo-audit and cargo-vet, CI on Linux and Windows, a nightly placeholder, MIT OR Apache-2.0. Commonware v2026.11.0 (`2a4fd93`) recorded in `docs/spec/consensus.md`; crates get it when they first use it. A transport hard rule was added to `CLAUDE.md`.
- 2026-12-08: guards and lints (branch `fix/guards-and-lints`): `guard_bash.py` checks each `git push` by its refspec destination, so "main" later on the line no longer blocks a push (smoke tests: `python3 -m unittest discover -s .claude/hooks`). Workspace Clippy lints deny `unwrap_used`, `expect_used` and `panic`; `clippy.toml` allows unwrap and expect in tests.
- 2026-12-08: merge policy (`CLAUDE.md`, kestrel-dev skill): only pull requests limited to non-spec docs, READMEs, `prompts/` and the CLI's output style are auto-merged; everything else, and any mix, waits for the owner. Project plugins enabled in `.claude/settings.json`.
- 2026-12-08: signer spec drafted (branch `spec/signer`): `docs/spec/signer.md`, decisions 0002–0007, requirements and an upstream issue draft in `docs/spec/consensus.md`. Owner decisions taken while drafting:
  - no proposer signature (the design's signing roles and slashing table were updated);
  - deterministic ML-DSA for votes;
  - no Commonware storage patch: single-section journal damage, later reclassified as open finding F1;
  - one BINDING field in the signer record;
  - a never-reused key set;
  - no proof of possession;
  - no machine-ID binding;
  - no own-key double-vote signal before M3;
  - at a coordinated restart keys carry over and only retired keys rotate;
  - the chain ID is the genesis hash for every chain.
- 2026-12-08: signer spec revised after Codex rejected PR #4. Owner decisions:
  - Windows validators run under WSL2 (decision 0008);
  - the root `CLAUDE.md` signature rule now covers consensus, transaction and network-identity signatures, with offline keys standalone SLH-DSA (decision 0009, hard-rule change approved);
  - journal damage became open finding F1 (decision 0004).
  Fixes:
  - atomic rebinding on successor adoption, a "no vote yet" state, and the full chain ID in journal names;
  - a durable handoff before voting (K0);
  - same-epoch rollback as an explicit gap;
  - signed, once-counted, size-bounded restart reports;
  - restart rotations through R1/R2;
  - resuming an interrupted retirement;
  - the D4 conflict table with kind bytes and canonical decoding;
  - corrected citations, and tests T10–T12.
  O1 stays open.
- 2026-12-08: Codex findings saved (`prompts/reviews/signer-spec-codex-findings.md`) and checked one by one. Second pass:
  - replay guarantees stated exactly;
  - canonical point decoding;
  - old-chain refusal after adoption;
  - report quorum from frozen committee members, anchored at the checkpoint;
  - importers re-apply rotations sequentially;
  - AR3 broadened to journal-only rollback;
  - tests T13–T15.
- 2026-12-08: Codex re-review at `36ec2a5` rejected again; findings appended to `prompts/reviews/signer-spec-codex-findings.md`. Owner decisions:
  - Patch 4 stops the node on conflicting own votes at replay (decision 0010, upstream issue draft 3);
  - AR3 widened to any joint rollback of the signer record and journal: restores are safe only through the wizard;
  - restart reports carry a declaration ID.
  Fixes:
  - adoption checks predecessor eligibility and persists the genesis before rebinding;
  - retirement always leaves a marker that `rotate-key` also resumes;
  - the highest certificate per reporter is kept;
  - WSL2 USB scope;
  - an ordered trace for the finalize pass bar;
  - test corrections.
- 2026-12-08: scope cut on the signer spec. Coordinated restart is deferred to M4 (decision 0007); until then a halted testnet is reset with a fresh genesis and fresh keys. Removed: restart reports and genesis, the declaration ID, the `authority-restart-report` role, adoption and rebinding, tests T7 and T11. Rotation (R1–R4) stays as spec and is built in M3; in M2 a retired validator sits out until M3 or a reset. The flush test no longer detects devices. `docs/spec/signer.md` went from 586 to 462 lines.
- 2026-12-08: Codex round 3 (saved in the findings file) passed under the merge rule: no released conflicting vote. Applied its follow-ups: the safety property is "never releases two conflicting votes", with a signing-boundary test (T16); the conflict stop is limited to views above the replay floor; K5 returns to its caller and prints an M2 sit-out message; design restart references are marked M4; batch spreading is no longer called Patch 4.
- 2026-12-08: owner merged PR #4 (signer spec).
- 2026-12-08: rename (branch `docs/rename-kestrel`): "Kestrel 3" is now "Kestrel" across the repository, and the design moved to `docs/design/kestrel-testnet-plan.md`. Mentions of Kestrel 1 and 2 and of `kestrel-pos` are unchanged. The signer spec's opening line now says the signer "never releases two conflicting votes", matching its safety property. No rule or meaning changed.
- 2026-12-08: owner merged PR #5 (rename) and PR #6, which names the earlier prototypes in the design as "the earlier Kestrel prototypes, `kestrel-pos` and its successor".
- 2026-12-08: wallet-trust spec drafted (branch `spec/wallet-trust`): `docs/spec/wallet-trust.md`, decisions 0011–0015. It covers the trust anchors and their revocation, checkpoints and the 154 h trust window, terminal epoch headers and catch-up, the three promises and their CLI screens, state, receipt and saved proofs, retention, sizes at 7 and 20 validators, and S4 tests T1–T7. Owner decisions:
  - a `history_root` header field, a Commonware MMR over earlier block digests (decision 0011);
  - trust updates with the release key's pre-signed self-revocation (decision 0012);
  - **staged build** (decision 0015): every format is fixed now, and validators write all header fields from M2. The M2 wallet verifies only finality certificates and balance and absence proofs, plus freshness. M3 adds epoch handoff, catch-up and checkpoints. Trust updates and revocation come in M4. Receipt proofs (recent and old), saved proofs, the history promise, retention and the 7-day restore come in M4–M5.
- 2026-12-08: Codex round 1 rejected the wallet-trust spec. The verbatim review is saved in `prompts/reviews/wallet-trust-spec-codex-findings.md`. Revised.
  - Owner decisions:
    - recent receipt proofs move to M2, and a nonce advancing alone is "Included, unconfirmed" (decision 0018 supersedes 0015);
    - the trust window (now 153 h, with validator timestamp error J) and M3 checkpoints are gated on the staking spec's accountability invariant (decision 0016 supersedes 0013), with new open finding F2;
    - the release-key compromise model is corrected: revocation suspends anchors rooted in R-installed checkpoint keys, revocation state survives resets, and binary pins are ordered by generation (decision 0017 supersedes 0012);
    - the Windows wallet runs under WSL2 (decision 0019), and upstream issue draft 4 asks to split QMDB proof verification from the runtime;
    - epochs are a fixed block count of about one day, with the exact number set in M3;
    - history completeness is accepted, with a receipt-sum warning (H5);
    - account keys are stored apart from the balance leaf (note for the execution spec).
  - Fixes:
    - one anchor-acceptance predicate (E4), with canonical epoch mapping, terminal boundaries and monotonic anchors;
    - a usable anchor is never overridden;
    - conflict checks run before monotonic filtering;
    - one commit point (Commonware `Metadata` plus content-addressed objects);
    - per-command budgets, and a finalization fuzz target;
    - the canonical QMDB operation order, with root-equivalence test T9;
    - bounds from Commonware's `max_encode_size`;
    - RT6 wording;
    - corrected citations;
    - tests T8–T11, checked against Codex's missing-tests list;
    - H5 may be dropped by the execution spec if it would need receipts for every reward or fee change;
    - the signer spec's payload is corrected to the 100-byte coding commitment.
- 2026-12-08: Codex round 2 on the wallet-trust spec found four Highs; the owner's summary is saved as Round 2 in the findings file (verbatim text not available). All four fixed (decision 0020 supersedes 0017):
  - a checkpoint is adopted only if it is itself within the window, and recorded checkpoints are kept separate from adopted ones;
  - usability is rechecked before every trust transition and every verified output (E6);
  - Received ✓ needs `status = 0` and a transfer;
  - revocation commits sync the Metadata twice (the signer spec's K5 pattern).
  Also, replacing the checkpoint key suspends its anchors, and H3 reads "Nonce advanced; payment unconfirmed". Regression test T12. Review closed by the owner: no round 3.
- 2026-12-08: merge policy (branch `policy/design-owner-merge`): `docs/design/` joins the owner-merge list in `CLAUDE.md` and the kestrel-dev skill.
- 2026-12-09: owner merged PR #7 (wallet-trust spec) and PR #8 (design merge policy).
- 2026-12-09: crypto spec drafted for spike S2 (branch `spike/s2-crypto`): `docs/spec/crypto.md` and decision 0021 (deterministic signing for every role, the ID preimage, the ZIP-215 difference). Codex spec-mode prompt in `prompts/reviews/crypto-spec-codex.md`.
- 2026-12-09: spike S2 built test-first in `kestrel-crypto` on stacked branches `spike/s2-composite`, `spike/s2-ids-slh`, `spike/s2-kdf` and `spike/s2-difftest`:
  - the RFC 10073 composite with deterministic signing and canonical decoding (passes the RFC 10073 vector and the NIST ACVP ML-DSA-44 sigVer vectors; 21 non-canonical vectors, 12 of which ZIP-215 alone accepts);
  - message-hash IDs; SLH-DSA-SHA2-128s (passes the ACVP keyGen and sigVer vectors); context separation across all seven roles;
  - BIP-39 → PBKDF2 → HKDF derivation (passes the BIP-39 reference vectors);
  - **pass bar met:** zero disagreements with libcrux and aws-lc-rs across 2,041,239 mutated composite, 1,029,999 ML-DSA-44 and 1,037,466 Ed25519 inputs (release build), and no mutated input accepted by any verifier. Every non-canonical vector is rejected. Two classified differences are pinned by vectors: Kestrel accepts small-order-component signatures that cofactorless verifiers reject (N5), and it rejects small-order keys under which the references accept forgeries;
  - constant-time and zeroize checks recorded in the spec (Z1, Z2): the residual risk is compiler copies of secrets on the stack (open question 4);
  - nightly CI runs the full differential counts and the new fuzz target `crypto_composite_verify`; PR CI runs 400 inputs per test.
- 2026-12-09: S2 revised after Codex round 1 on the spec (`prompts/reviews/crypto-spec-codex-findings.md`) and the code (`prompts/reviews/crypto-s2-code-codex-findings.md`). Owner decisions: hedged ML-DSA for transactions (votes stay deterministic), ZIP-215 kept, 32-byte Bech32m addresses, no stack scrubbing (decision 0021). Changes:
  - spec: vote kinds mapped to Commonware's namespaced messages (C4), key purposes and reserved entries (C3), N5 classes (a)–(c), the exact differential contract (D5, D6), the zeroization guarantee and its limits (Z1), phrase and network bounds (K1, K3), addresses (A1–A3), cross-platform vectors (V2); the signer and wallet-trust specs and the design follow the 32-byte address;
  - Ed25519 now signs with `ed25519-dalek` 3.0.0 (it wipes its expanded key; `ed25519-consensus` left the nonce prefix in freed memory), with byte-identical signatures checked on 500 random keys; `ed25519-consensus` stays the only verifier;
  - every signing key carries a purpose checked at signing; `Suite::from_id` and `Network::from_id` reject reserved and inactive values; raw-context verification is test-only;
  - `tests/secret_cleanup.rs` scans freed heap memory for key, phrase and seed bytes;
  - the differential harness requires every honest base to pass every verifier, rejects malformed `KESTREL_DIFF_ITERS`, runs libcrux's portable and AVX2 ML-DSA explicitly, and pins every reference verdict on the N5 and non-canonical vectors;
  - nightly runs the crypto suite in release on Linux and Windows (SLH-DSA signing vectors);
  - new branch `spike/s2-address`: fingerprints and addresses with `bech32` 0.12.0;
  - cargo-vet imports the Mozilla, Google and Bytecode Alliance audit sets.
  - **pass bar met again** with the new harness (release, i5-13600K, libcrux portable and AVX2): zero disagreements across 2,041,239 composite, 1,029,999 ML-DSA-44 and 1,037,466 Ed25519 inputs; every honest base (40,730, 29,608 and 37,172) accepted by every verifier.
- 2026-12-09: owner approved the round-1 additions (hedged signing for handshake and payment-request; `ed25519-dalek`, `getrandom`, `bech32` and test-only AVX2; key purposes and `from_id` rejection; the 32-byte address changes). `zeroize-audit` and the constant-time check were rerun on the round-1 stack, and Z1 and Z2 were updated. Nothing new needed fixing: no missing wipes, the volatile wipes are present at O2, Kestrel's own code has no divisions, and only `bech32` encoding adds public-data divisions at opt-level `z`.
- 2026-12-09: Codex re-check of S2 (round 2): APPROVE WITH FIXES, saved verbatim as Round 2 in both findings files. Fixes, closing S2:
  - the scanning allocator in `tests/secret_cleanup.rs` read padding bytes that were never written, and Miri flagged it as undefined behaviour. It is replaced by a type-level check that every key type and secret buffer is `ZeroizeOnDrop`, with `ed25519-consensus`'s key and a plain array as positive controls; the test passes under Miri. Z1 now says exactly what is tested and what rests on upstream `ZeroizeOnDrop` and Rust's drops;
  - hedged signing takes its generator as a parameter; `os_randomness_failure_is_an_error` shows that a failing generator gives an error, with no fallback and no panic;
  - D1 signs half its composite bases with hedged ML-DSA, drawing randomness from the seeded stream. Release run: 2,041,188 composite inputs, 0 disagreements, and all 40,732 honest bases accepted by every verifier;
  - new fuzz target `crypto_address_decode` (60 s locally, about 22 million runs, no failure).
- 2026-12-09: owner merged the S2 stack (#9–#14).
- 2026-12-09: consensus spec drafted for spike S1 part 1 (branch `spike/s1-consensus-spec`): `docs/spec/consensus.md` rewritten, decision 0022 (proposed), Quint model `crates/consensus/quint/weighted_simplex.qnt`, Codex prompt `prompts/reviews/consensus-spec-codex.md`. Findings from the pinned code:
  - Commonware's batcher assembles after 2f + 1 signers and `expect`s success, so a weighted scheme alone would panic on light quorums. Under n = 3f + 1 and the design's cap (3 × top-f weight < W), seat counts and weights always agree (spec W3, proved by hand and in Quint), so Patch 1 is a committee check plus weighted certificate verification and changes no Commonware file (owner question O-C1);
  - without certificate broadcasts, a node stuck in its current view has no way out, because the resolver only fetches lower views. Patch 3 adds a fetch of the current view on each nullify retry (new mechanism, O-C2);
  - the fork is a vendored `commonware-consensus` with one patch file per patch (O-C3).
- 2026-12-09: Quint runs reset to 5,000 samples per instance with a 10-minute cap (spec M5). All instances pass in 3–6 minutes with every witness reached, and the negative control fails as required. To reach the witnesses, the model's steering was improved; it now loads in Apalache too, but bounded `quint verify` stops at depth 4 within the cap, too shallow for a finalization. The 100,000-sample runs moved to a new nightly CI job, `quint-model`.
- 2026-12-09: owner decisions on the consensus spec:
  - O-C1 approved: n = 3f + 1 under the cap, with the batcher unpatched. W3 now carries the proof.
  - O-C3 approved: a vendored `commonware-consensus` with one patch file per patch.
  - O-C2: checked against the pinned code. CW's resolver serves the right certificate but never requests the current view, so L3 stays, cut down to one voter call to the existing ancestry request with no resolver change.

  Decision 0022 is accepted. `crates/consensus/CLAUDE.md` and the design's Patch 1 and Patch 3 paragraphs are updated.
- 2026-12-09: Codex round 1 on the consensus spec returned approve with fixes (`prompts/reviews/consensus-spec-codex-findings.md`). All fixes are applied:
  - L3 is bounded to one stalled-view ask per node, which needs a small resolver change; T17 tests the bound;
  - L3 recovery is eventual under stated assumptions, and its latency is measured;
  - the Quint model is scoped (M2a);
  - committee admission is separate from the shared verifier;
  - W5 and B2 separate equivalence from reconstruction;
  - the leader configuration is pinned (O-C6);
  - the nightly negative control asserts a real violation;
  - new tests are added, and every rule's evidence is labelled.

- 2026-12-09: S1 PR 1 (branch `spike/s1-vendor`): `commonware-consensus` 2026.11.0 is vendored byte for byte, with the patch-file layout and no patches yet.
  - `scripts/vendor-check.sh` (F1) checks the crate digest against crates.io, the git commit, the applied patches and the resolved path.
  - `scripts/vendor-upstream-tests.sh` (F2) runs Commonware's suite on the vendored source inside its git workspace: 1,321 passed, 310 skipped by upstream's default profile, about 2 minutes.
  - The Windows CI job now excludes `kestrel-consensus` (decision 0008).
  - Supply chain: cargo-deny ignores `paste` (RUSTSEC-2024-0436, unmaintained); 308 cargo-vet exemptions were added by `regenerate exemptions`.
- 2026-12-09: S1 PR 2 (branch `spike/s1-patch2`): Patches 1 and 2 in `kestrel-consensus`, test-first (the red commit holds the tests against stubs).
  - `AdmittedCommittee` (W1), Q in u128 (W2), `CommitteeVerifier` (the weighted V5 check that wallets share) and `Scheme` (V2, V4, V6) on the composite signature; no upstream file changes.
  - 37 tests (2.2 s), all of the spec's W and V test names. Vectors in `crates/consensus/vectors/`. Fuzz targets `consensus_certificate_decode` and `consensus_vote_decode` ran 120 s each with no findings.
  - Flagged for the owner, with no spec change: `assemble` reports seat numbers in CW's `InsufficientAttestations`; `sign` also returns `None` if signing fails; committees are passed as decoded members until the protocol crate has the record codec.
  - Codex round 1 (approve with fixes, `prompts/reviews/s1-pr2-patch2-codex-findings.md`), applied with red tests first:
    - the certificate decoder checks all counts in fixed-size scratch before allocating (V7);
    - `CommitteeVerifier::vote_id` is the production vote ID, used in the vectors (V11);
    - each non-canonical crypto fixture is rebuilt over a vote with its own key, with the honest signature as the control (V4);
    - a below-quorum certificate costs no signature check;
    - popcount once; W1's cap check reuses E3's total.
- 2026-12-09: S1 PR 3 (branch `spike/s1-patch3`): Patch 3, `vendor/commonware-consensus.patches/0003-local-certificates.patch`, test-first (the red commit holds the tests against stubs).
  - L1: the voter journals, reports and hands certificates to the resolver but no longer broadcasts them. L2: the nullify retry still broadcasts its entry certificate.
  - L3: on a nullify retry the voter sends `Stalled { view }`; the resolver keeps at most one `Until::Stalled` ask, replaced by a higher view, settled by a covering nullification, retired by finalization, kept across floor raises; the overflow queue keeps only the highest `Stalled`.
  - The spec's L1–L3 unit tests live in the vendored actors and run under F2. F2: 1,333 passed, 310 skipped (upstream profile), none excepted; three upstream tests are adapted (listed in the patch header).
  - Owner decisions on #18, written into L3 and the T3–T6 checks:
    - a `Stalled` at or below the last accepted view is ignored, and each epoch's new resolver starts afresh (test `stalled_view_restarts_with_new_epoch`);
    - Patch 3 carries `kestrel_l3_recovered_total{kind}`, the first certificate delivered for each stalled ask (test `stalled_recovery_counted_once_per_ask`);
    - the L3-off switch is test-only;
    - a stalled ask answered by a notarization stays open (no change).
  - The patched files are formatted with rustfmt run directly on them: `cargo fmt -p commonware-consensus --check` in Commonware's workspace reported nothing and missed long lines.
  - Codex round 1 (approve with fixes, `prompts/reviews/s1-pr3-patch3-codex-findings.md`), applied with red tests first; the owner asked for no further round:
    - at most one stalled-ask retirement is pending in the resolver engine's mailbox: it reads a shared bound when applied, and the replacement fetch opens only after it has applied (test `stalled_retirements_coalesce_under_backpressure`, on the real engine mailbox);
    - the counter counts a reply only while its stalled ask is unsettled, also on mixed keys (test `stalled_recovery_counts_only_unsettled_asks`, which covers the finalization label too);
    - the L1 test checks the exact certificates given to the resolver, the reporter's events and the journal replay after a restart;
    - the two upstream tests that waited for routine broadcasts are adapted, not excepted: one keeps the reporter and resolver deduplication checks, the other the nullification as the retry's entry certificate;
    - L3's duplicate paragraphs are merged; voter comments no longer call reporting a broadcast.
    - Not unit-tested: the run-loop branch that opens a deferred fetch as soon as the retirement applies. The backpressure test opens it through the voter's repeated `Stalled`, the fallback path.
- 2026-12-10: S1 PR 4 (branch `spike/s1-patch4`): Patch 4, `vendor/commonware-consensus.patches/0004-replay-conflicting-own-votes.patch`, test-first (the red commit holds the tests).
  - R1: `Round::replay` keeps the proposal of the first replayed own notarize and own finalize, and panics on a later own vote of the same kind for another proposal. R2: certificates are not compared. R3: unchanged upstream code skips artifacts at or below the replay floor.
  - Tests `replay_conflicting_own_notarize_panics` and `replay_conflicting_own_finalize_panics` (each in both orders), `replay_same_own_vote_twice_ok` and `replay_own_notarize_with_other_certificate_ok`, in `voter/round.rs`, run under F2. No upstream test is adapted or excepted.
  - R3 has no unit test: T13 (PR 5) covers a conflicting pair above the floor and gains cases at and below it (see Up next).
  - Codex review (approve with fixes, Lows only; `prompts/reviews/s1-pr4-patch4-codex-findings.md`), applied; the owner asked for no further round:
    - the spec's failure row and replay argument are limited to views above the configured replay floor, and say the panic comes before live voting, after any earlier replay reports;
    - the crate README's ownership summary names Patch 4;
    - the R2 test also replays both own votes first and both certificates first;
    - follow-ups for PR 5 (T13 at and below the floor) and M1 (`catch_panics`) are recorded below.
- 2026-12-10: S1 PR 5a (branch `spike/s1-sim-harness`): the simulation harness in `kestrel-sim` and the safety scenarios T1, T2, T12, T13, T14 and V10.
  - Every node is CW's real engine from `vendor/` (voter, batcher, resolver, Patches 3 and 4) over Kestrel's `Scheme`, with CW's mock application and reporter, on the deterministic runtime and the simulated network with the spec's "home" link profile. The crate is `#![cfg(test)]` with dev-dependencies only, so CW's `mocks` feature never reaches a node build.
  - Checked at the end of every scenario: one finalized block per view and no skipped finalized view; every accepted certificate passes V5; no honest node releases two votes that conflict under D4 (judged on its vote channel as each vote leaves); no finalize released before its block is synced (B3, against the node's block store). Unit tests show the D4 and B3 judgments trip.
  - T1: CW's twins cases at n = 4 and 7, equal and skewed weights; 4 sampled cases each in PR CI, and the full campaign (160 cases, about 75 s) in the nightly `long-simulation` job. Honest members get a real resolver channel (CW's twins tests predate Patch 3 and use an inert one).
  - T2: the f heaviest, then the f lightest, offline at n = 7 and 13; every finalization weighs at least Q.
  - T12: a journal restored from a copy double-votes; the run requires X's conflicting notarize and peers' `ConflictingNotarize` naming X. The skip policy is disabled in this scenario (a silent leader would be skipped at once).
  - T13: both orders of conflicting own notarizes and finalizes stop the member at replay before it votes; the rest finalize. The pair exactly at and below a configured replay floor is skipped: startup completes, the member votes above the floor, and nothing is replay-reported. Controls: the same vote twice runs; above the floor the first vote is replay-reported, so the "not reported" check can fail.
  - T14: five forged finalizations (weight Q − 1, bitmap n − 1 and n + 1, an extra signature, one bad signature) from non-members; every member blocks each sender and acts on none.
  - V10: one subject with changed signature bytes (Ed25519 S + L, ML-DSA hint padding, a flipped bit) gives no evidence through CW's batcher and reporter; every member blocks the sender.
  - `engine_config_is_pinned` asserts the harness's O-C6 leader configuration.
  - Root `Cargo.toml`: dependencies and `kestrel-crypto` build at opt-level 2 in dev and test profiles (debug assertions and overflow checks stay on). Unoptimized, n = 7 for 50 views took 30 s; now 2.7 s.
  - CI: the Windows job also excludes `kestrel-sim` (it builds on Commonware's runtime); the job's name is unchanged, so the ruleset's required checks are too.
- 2026-12-10: Codex rejected S1 PR 5a (`prompts/reviews/s1-pr5a-sim-harness-codex-findings.md`; harness assurance gaps). Applied, red first (self-tests committed failing, then fixed):
  - M3: every finalization report of every honest node is recorded, and every finalized block must lie on the highest one's ancestry, followed by parent digest (read from the mock blocks the relay carries) down to genesis or the floor. Self-tests: a cross-view fork and an unknown ancestry fail it.
  - D4 and B3 are judged at every place an own vote leaves the voter: the vote channel, the batcher (CW's batcher reports each vote it accepts, own included) and replay's reports, through a tap on the reporter. Self-tests: votes seen with the channel unwatched; a replayed conflicting notarize; same subject with other bytes is no conflict.
  - Kill: everything a node runs (engine, application, block writes) is under one task, and `Sim::kill` waits for teardown. Self-test: a kill during a slow block write leaves no block written and no vote made or sent, and the member restarts. T12 now proposes only after the restarted member has replayed. The README states the storage model: each open sees only synced bytes, so a kill loses unsynced writes, as a power cut does.
  - T13 asserts the exact Patch 4 panic (file and message) and no panic at or below the floor; every scenario's check fails if a node it still runs has stopped.
  - V10 asserts no raw evidence report and that every member took CW's same-subject comparison branch ("invalid signature", from CW's logged block reasons); mutations are made by name from the actual vote; a second valid signature (hedged ML-DSA) is added through the test-only `test-hedged-vote` feature of `kestrel-crypto` and `kestrel-consensus`, which a release build refuses.
  - Every scenario, T1 included, asserts CW's `assert_no_invalid` on honest reporters.
  - Owner decisions: the build profile stays; the mock application is for the safety tests only; PR 5c measures with Commonware's real coded block spreading and realistically sized dummy payloads at 300 payments/s.
- 2026-12-10: Codex round 2 on S1 PR 5a (reject, narrow; saved as Round 2 in the findings file). Applied; no further Codex round (owner verifies):
  - panic capture: one process-wide hook recording into a buffer scoped to the current thread, so parallel `cargo test` threads do not mix; `cargo test -p kestrel-sim` passed five times in a row, and nextest passes;
  - B3 and D4 at enqueue: the vote channel tap moved from the network's split forwarder into the sender (`observer.rs` `Watched`), which CW's voter calls right after enqueuing the vote to its batcher with no await between; a vote the rate limit refuses is still judged (`votes_are_judged_even_when_rate_limited`);
  - V10 asserts each block's source site, the notarize same-subject comparison line read from the vendored `batcher/round.rs`, not only its text;
  - the M3 walk binds each root to its configured view (`floor_root_at_another_view_fails`).
- 2026-12-10: S1 PR 5b (branch `spike/s1-sim-recovery`, #21, stacked on #20): T3–T6 and T17 with the L3 recovery checks. Owner decisions taken before it: `test-hedged-vote` approved without an audit rerun; PR 5a's test-only helpers, T12's wait for replay, the documented batcher-drop gap and the always-allowed sim sender accepted.
  - Patch 5 (`0005-test-only-l3-hooks.patch`, spec H1–H3; a new vendored diff, flagged for owner approval under F3): compiled only under `cfg(all(feature = "mocks", debug_assertions))`, the resolver logs stalled-view reports and the certificates it counts, and ignores stalled-view reports inside `with_l3_off`. No new feature: a first version had one (`kestrel-test-l3`, refused by `compile_error!` in release), but CI's upstream suite builds the crate in Commonware's workspace, which does not declare it, so `unexpected_cfgs` failed there. Red first: the L3-off runs left the stalled view until the switch was wired. `vendor-check` passes with three patch files.
  - The L3 check (`sim/src/l3.rs`): the same seed with L3 on and off; with L3 on the node leaves its stalled view and votes again, the certificate its voter left by is byte for byte the reply counted for its stalled ask (every counted reply is checked the same way), of the expected kind, and its counter counts it; with L3 off it stalls in the same view, never leaves it in 30 s, and nothing is counted. Certificate-channel messages to the node are dropped; a hold drops its votes at the stalled view or above until the rest are past it + 3. By nullification every node refuses certification (answers `false`) from that view until the node has left it.
  - T3: the f heaviest cut 60 s (the rest finalize; the cut ones return through L3), then f + 1 (nothing finalizes after 2 s; progress resumes); L3 checks by finalization and nullification. T4: n = 4, a Byzantine member withholds its votes for the views it leads from one honest member over 100 views; that member never notarizes them and votes again within four views; L3 check by finalization. T5: late join (30 s; 5 minutes nightly), its own L3 check, and it finalizes past where it joined. T6: random kill and restart every 10–60 s (3 minutes; 30 nightly), at least one kill mid-write, each restart votes again while the rest finalize, every finalized block synced at over W/3; L3 checks by finalization and nullification. T17: finalize votes dropped after minute 1 (3 minutes; 30 nightly), one member cut 10 s in every 30; at most one open resolver fetch at every sample (so at most one stalled ask), stalled views only rise, each stall left, every counted reply correlated, both notarization and nullification seen, and after the filter lifts finalization resumes and open fetches fall to zero.
  - The nightly lengths passed once by hand: T5 at 5 minutes, T6 at 30 (41 kills, 10 during a block write), T17 at 30 (at most one open fetch).
  - Deviations, in the spec: T5's B4 and T6's B2 wait for PR 5c (no marshal or coded blocks); T17 reads stalled asks through CW's resolver fetch gauges (at most one fetch of any kind open at every sample), not by counting them inside the patch.

- 2026-12-10: Codex review of S1 PR 5b (approve with fixes; `prompts/reviews/s1-pr5b-sim-l3-codex-findings.md`). Owner decisions: Patch 5 approved, with its hook logs capped; no further Codex round (owner verifies). Applied:
  - Patch 5 is now "test-only simulation hooks" (spec H1–H5). It is compiled into Commonware's own tests and debug builds with `mocks`, and every hook is inert outside `kestrel_test::capture`. Each log has a fixed maximum (65,536 events, 4,096 entries); drops are counted, and the checks fail on any.
  - H2's ordered trace: each voter start, stalled report, counted reply (with a reply id that tags the voter message carrying it) and view transition (with the reply the voter was applying when it moved). The L3 check credits an exit to a reply only through that tag, in the same incarnation. The reader's tests cover the same bytes arriving after the voter left, a restart, and an exit with no later vote (`l3_tests.rs`).
  - The L3-off check reads view transitions, from 30 s after the first stall. With the switch disabled, all six L3-off halves fail on transitions (T3 12 and 12, T4 14, T5 1, T6 11 and 12).
  - H4 counts open stalled-ask subscribers through delivery verdicts and retirement. `kestrel_open_stalled_asks_follow_verdict_and_retirement` samples one while its reply awaits the verdict. T17 uses the count and requires a fresh stall, and its exit, every cut.
  - H5 crash points: T6 kills at each point in turn (before and after a block write, after its sync, before and after a journal sync). It checks finality while the victim is down and marks a block write only once it starts. The synced-block sets are snapshotted once.
  - T3 states its 2 s grace period and compares finalization reports node by node. T4 requires both recipients' notarization and finalization of every view B leads, over views 5–104.
  - Commonware's suite on the vendored source (F2) passed by hand: 1340 tests, the three new Patch 5 tests included.
  - The nightly lengths passed again by hand: T5 at 5 minutes; T6 at 30 (41 kills, every crash point hit, 11 after a block write started and before its sync); T17 at 30 (at most one open stalled ask; exits credited to both notarization and nullification replies).

- 2026-12-10: S1 PR 5c part 1 (`spike/s1-sim-coded`): the coded stack in the sim. Commonware's coding marshal, shard engine and `Marshaled` run under Simplex with dummy-payload blocks (300 payments/s of 2.6 KB; blocks every 250 ms loaded, 2 s idle; nothing executed). The ledger and checks are payload-generic, so coded runs keep M3, D4 and V4/V5. Bytes and timestamps are measured from outside the engine. Simulation results (CW deterministic runtime, home profile, no CPU time charged; host i5-13600K, Fedora 45, Linux 7.3.6; 5-minute windows):

  | Run | n | finality p50/p95/p99 ms | payment proxy p50 ms | upload max Mbps | bars |
  | --- | --- | --- | --- | --- | --- |
  | loaded healthy | 7 | 287/307/315 | 415 | 13.62 | met |
  | loaded healthy | 13 | 334/350/357 | 475 | 16.95 | met |
  | idle healthy | 7 / 13 | 173/191/197 / 181/194/199 | – | 0.14 / 0.27 | met |
  | T8 lossy (5% loss, 100–200 ms jitter) | 7 | 1,050/3,250/4,272 | 39,579 | 10.84 | missed |
  | T8 lossy | 13 | 1,108/2,939/4,250 | 44,433 | 12.53 | missed |
  | 1/3 of stake cut 100 s, reconnected | 7 | 286/315/482 | 437 | 14.99 | met |
  | 1/3 of stake cut 100 s, reconnected | 13 | 332/414/783 | 506 | 18.58 | payment p50 missed by 6 ms |
  | one validator off, skip on | 7 | 300/333/360 | 439 | 13.62 | met |
  | one validator off, skip on | 13 | 349/389/431 | 507 | 16.86 | payment p50 missed by 7 ms |
  | one validator off, skip off | 7 | 404/679/691 | 926 | 12.98 | missed |
  | one validator off, skip off | 13 | 394/778/788 | 812 | 16.10 | missed |
  | loaded, keys in every transaction (3,950 B) | 7 | 493/520/534 | 716 | 19.64 | missed (finality, payment) |
  | loaded, keys in every transaction (3,950 B) | 13 | 1,078/1,093/1,098 | 5,648 | 22.83 | missed |

  Under T8, message loss dominates. The simulated network drops whole messages and never retransmits them. Loss alone: 265 of 344 views finalized at n = 7. Jitter alone: every view finalized, with finality p50 about 0.8 s. With loss, the chain finalizes about 200 payments/s against 300 offered, so the backlog and the payment latency grow for the whole run. Shards are about 90% of upload.

  Transaction wire size: 2,600 bytes, the design's plain transfer. An account's sender keys travel only in its first outgoing transaction (about 1.35 KB extra), so the rows above carry no keys, and the "keys in every transaction" rows (3,950 bytes) are the worst case.

  With keys in every transaction, the 50 Mbps uplink dominates, through bursts rather than average load. Upload averages 23 Mbps at n = 13. In a control run, raising every uplink to 500 Mbps cut finality p50 from 1,079 ms to 186 ms.

  One validator powered off: CW's leader-skip policy, which nullifies an inactive leader's views early, is what keeps the bars. Without it, every view the dead member leads waits out the 1 s leader timeout. Only about half as many views fit in the window (610 against 1,311 at n = 7), and the payment p50 roughly doubles.

- 2026-12-10: S1 PR 5c part 2 (`spike/s1-sim-coded-2`, stacked on part 1), simulation results:
  - **T5 coded:** a member joining 30 s late synced 115 blocks through marshal in 11.3 s, and finalized a new block 3.3 s after joining.
  - **T6's B2 run:** the unrebuildable notarized view was nullified and never finalized. With the drops off, the run fails, as it should.
  - **T9:** at n = 7, a member limited to 5 Mbps each way falls behind at 300 payments/s: none of its 4 blocks finalized, it voted in 26 of 53 views, and its finalization reports lag up to about 26 s. The junk flood changes nothing; the member blocks the flooder. The other members' gaps stay within one timeout (1.65 s).
- 2026-12-10: Codex review of PR 5c, "approve with fixes" (`prompts/reviews/s1-pr5c-sim-coded-codex-findings.md`), applied without a further round. Owner decisions: the speed bars apply to healthy runs only (under loss and jitter, safety and resumption, latency reported); a TCP-like loss row; no simulation-only epoch driver for T7; leader skip on by default; the idle 3 s leader timeout stays under O-C6.
  - **B3 on the coded stack** is now checked at every finalize release, against the runtime's durable bytes of marshal's caches, and by a coded signer killed inside the send of its finalize whose reopened caches hold the block. Archive repair is checked separately, waiting up to 120 s for lagging members.
  - **Corrected healthy numbers** (5-minute windows, every finalized block reported and stored at every member):

    | Run | n | finality p50/p95/p99 ms | payment p50 ms | upload max Mbps | samples |
    | --- | --- | --- | --- | --- | --- |
    | loaded healthy | 7 | 286/307/315 | 415 | 13.62 | 8,393 of 8,393 |
    | loaded healthy | 13 | 334/351/359 | 476 | 16.95 | 14,001 of 14,001 |
    | idle healthy | 7 | 173/191/197 | – | 0.14 | 1,050 of 1,050 |
    | idle healthy | 13 | 181/194/199 | – | 0.27 | 1,950 of 1,950 |

    The figures moved by at most 2 ms from those reported before: no healthy sample had been missing. Other 5-minute runs: T8 lossy 1,029/2,576/3,726 (n = 7) and 1,109/2,465/4,252 (n = 13), with 101 and 123 finality reports missing (members learning a block through a later finalization; no delivery missing); T8 TCP-like, lost copies resent after the link's timeout: 917/1,318/1,750 with payment p50 1,428 ms (n = 7) and 999/1,330/1,585 with 1,560 ms (n = 13), so dropping rather than delaying lost messages is what made T8's payment latency explode; cut and reconnected 285/314/642 and 332/418/776, payment p50 441 and 507 ms.
  - **T9** is checked view by view: each slow-led view cost about 1.05–1.15 s (one timeout), with at most one nullify per member. "Votes keep flowing" is **missed**: the 5 Mbps member's votes reach peers 5–14 s late, and from about 25 s on not before the run ends, flood or not, because its shard relays (about 7.6 Mbps) fill its uplink. `t9_votes_keep_flowing` holds the check and is ignored as a known miss (owner) until S1 part 2's shard pacing.
  - **T6** names the dropped-relay run the availability proxy and checks it after the leader returns: the block is never finalized and only the leader voted finalize, but certification of the nullified view completes late at two members once the leader serves the block (B2 allows it). New runs: the control (relays on) and holder loss within f rebuild the block and finalize it everywhere. Holder loss beyond f is not run.
  - **T5** targets every block any member finalized before the join: 115 blocks in 8.0 s (11.25 s was reported in error), first new finalization 3.3 s after joining; the two overlap.
  - Also: upload per validator and channel; a shared close/tail/report path; `checked_add` and decode tests for the dummy block.
- 2026-12-10: S1 part 1 closed: #22 and #23 merged by the owner.
- 2026-12-10: S3 owner decisions (decision 0023): deterministic handshake signatures, superseding 0021 for `handshake` only (code changed with it: `CompositeSigningKey::sign` hedges only `tx` and `payment-request`); wait for Commonware's release; the hybrid KEM on Commonware's traits (upstream ask: CW issue #6169), the once-per-process chain ID and ML-KEM from Commonware's aws-lc crate accepted; WSL2 mirrored networking required (Windows 11 22H2 or later) and a clock check after sleep and wake. S3 parked until the release.
- 2026-12-10: S3 handshake spec drafted (branch `spec/s3-handshake`). Upstream check: Commonware `main` merged SAKE generic over a `Kem` trait (#6030) and an aws-lc-backed ML-KEM crate (#6031) on 2026-12-09, both unreleased. No hybrid KEM upstream (combinator PR #5859 closed; issue #5905 describes ML-KEM-768 ‖ X25519). The spec adopts them with no Commonware patch: Kestrel adds a `Kem` (X25519MLKEM768), `ValidatorKey`'s verifier and a handshake signer. Patches 0003–0005 apply cleanly to `main` at `e8bfa4c`. Found: Commonware's `Signer` contract became "signing must be deterministic" on 2026-12-09, against decision 0021's hedged handshake (O-H1).
- 2026-12-10: S4 storage spec drafted (`docs/spec/storage.md`, branch `spec/s4-storage-proofs`): the QMDB instance for scheme 1 (`current::ordered::variable`, MMR family, SHA-256, 32-byte chunks), one merkleized batch per block, applied only at finalization; the history MMR (`merkle::full`) and receipt BMT; proofs built only from the finalized tip and self-checked before sending; state and history sync checked against a certified header. Findings in pinned Commonware: QMDB's root bagging is `BackwardFold` and fixed, not wallet-trust's `ForwardFold` (corrected); Current proves only against the present root, so "proofs against older state roots" are unsupported and, under wallet-trust S2, unneeded; `exclusion_proof` panics on an inconsistent log (O-S1). The provisional receipt's account fields grow to 32 bytes (decision 0021), so a receipt is 132 bytes.
- 2026-12-10: #24 merged (handshake spec stays a draft; Codex review when Commonware's release lands). S4 owner decisions (decision 0024): variable-size QMDB; both wallet-trust corrections approved; Commonware's `exclusion_proof` panics accepted as shipped (O-S1, corrected below).
- 2026-12-10: Codex round 1 rejected the storage spec (`prompts/reviews/storage-spec-codex-findings.md`, verbatim); all findings applied. Sync authenticates Commonware's ops root through `OpsRootWitness`, proves a safe start and rechecks the rebuilt root (Y1); history is rebuilt from boundary pins plus the retained digests, with header and receipt backfill and a genesis bootstrap (Y2–Y4); new G rules for the certification gate, parent-order application, publication after commit and restart checks; history is checked before and after each append; codecs, genesis and a storage configuration ID are pinned (Q1); proof serving and sync are bounded, reject invalid and expired requests first, and pin inputs across pruning; the failure table references F1; test T13 (sync from empty, interrupted, with bad peers). S4 runs live consensus at 7 and 19, with 20-member signed wallet fixtures; the design asks for tip state proofs and historical receipt proofs. Owner correction to O-S1: both `exclusion_proof` panics are invariant checks (init rewinds to the last `Commit`; emptying merkleization sets the floor to the commit), so no upstream issue; a test checks that a proof-task panic exits the process.
- 2026-12-10: Codex round 2 rejected the storage spec on two Highs (findings file, Round 2, verbatim); both are fixed, and so are the follow-ups. Sync has a fetch window of 8,192 operations past the returned prefix and a 64 MiB cap on fetched-but-unapplied data. Proof requests are capped at 128 bytes and admitted at an aggregate 200/s with a 256-frame backlog before decoding, and storage is read only inside a job; wallet-trust B1 gains the frame bound. One storage boundary record is written before either store moves, holding the expected MMR root after the append; QMDB, which cannot rewind, commits last, and restart recovers both stores to the record before WAL replay. Y1 verifies the last commit with `ProofExt` and requires s ≤ floor < e. Y2–Y4 handle genesis, the b..X.height range, RT3's recent finalizations and pruned peers. Codex confirmed that a Commonware-spawned task panic exits with 101 and a raw Tokio one exits 0, so the root `CLAUDE.md` now requires spawning through Commonware's runtime. No further Codex round (owner).
- 2026-12-10: #25 merged (storage spec approved).
- 2026-12-11: S4 PR 1, state (branch `s4/state`): `kestrel-execution::state` on Commonware's `qmdb::current::ordered::variable` with the pinned codec (values 1..=4,096 bytes), the storage configuration ID checked before any database opens and written only after genesis commits (a part-way `create` is refused, not reopened), scheme 1, one batch per block merkleized on its parent and applied only when finalized, and both absence-proof forms. Tests: Q1 (`qmdb_config_pinned`, `config_id_mismatch_refuses_open`, `interrupted_create_never_opens`, `value_bound_on_write`, `value_bound_on_read`, `vectors/state-genesis-root.json`), Q3 (`speculative_root_equals_applied_root`, `stale_sibling_batch_dropped`), Q5 (empty, one key, neighbours) and T9 (a), (b), (d), (e), (f). Each safety guard was removed once to confirm its test fails. Q4 moves to PR 2 with the boundary record; T9 (c) to PR 4. Owner rulings on #27: the configuration ID stays chain-independent (the chain ID covers genesis); the ID-written-last and `NotFresh` rule is added to storage spec Q1; the moves to PRs 2–4 are approved. Commonware check: #6030/#6031 still unreleased (latest v2026.11.0).

- 2026-12-11: #27 (S4 PR 1) merged.
- 2026-12-11: S4 PR 2, test first (every new test failed against stubs before the code was written):
  - 2a (`s4/history`): `history`, the persisted CW MMR (`Standard<Sha256>`, `ForwardFold`, `inactive_peaks = 0`), with staged batches chained on the applied MMR, `prune` and proofs at an anchor's size; `receipts`, the CW BMT over `H("KESTREL-RECEIPT", receipt)` leaves. Vectors `history-root.json` (M1) and `receipts-root.json` (R1). Tests M2 (`history_speculative_equals_applied`), M3, M4.
  - 2b (`s4/commit`): `store`. `certify` executes on the parent (state batch, receipt tree, history leaf), checks all three roots and syncs the block to the WAL (G1). `finalize` commits in parent order behind the boundary record (CW `Metadata`), then the MMR, then QMDB, then publishes (G2, G3), then prunes the WAL below h − 1. `open` recovers both stores to the record, replays the WAL and commits what consensus reports finalized (G4); anything else is `Corrupt`. Genesis goes through the same commit, with the configuration ID written last. Crash tests stop at all seven points and restart through a crashed deterministic runtime, which drops unsynced writes. Each guard was removed once and its test went red. The parent-order check and the next-height filter each cover the other, so only removing both goes red.
  - Flagged for the owner: the WAL entry and per-block bounds are provisional (storage spec O-S4); the HeaderV1-prefix reader lives in `kestrel-execution` until the protocol spec; `Store::open` takes consensus's finalized digests. Wallet-trust `receipt-proof-*` vectors move to PR 3 with the wallet's proof formats.
  - Commonware check: #6030/#6031 still unreleased (latest v2026.11.0).
- 2026-12-11: Codex rejected S4 PR 2 (`prompts/reviews/s4-pr2-history-commit-codex-findings.md`, verbatim; reviewer ran the tests). Owner rulings: the provisional WAL format and limits are accepted as O-S4; the header reader stays in `kestrel-execution` for now; G5 answers the catch-up question; WAL pruning below h − 1 is G2 step 4; test-only hooks are fine. Fixed, red tests first (pushed as their own commits before the fixes):
  - G4: the MMR opens whole, so a complete leaf past the boundary halts instead of being truncated (`History::init` loses `init_at_most`); replay checks each WAL block's lineage, halts on a missing parent and drops only stale forks; consensus's finalizations are sorted (conflicting or stale ones halt, unheld ones are returned); pruning resumes on open; replay holds one block at a time; QMDB's bounded reopen is noted and unneeded.
  - G5 (new): `Store::deliver` certifies and commits a delivered finalized block, idempotent across duplicates and a crash before acknowledgement. In the sim every coded member now executes each block marshal delivers before acknowledging it, against a reference executor (`sim/src/coded/exec.rs`); `s4_offline_member_catches_up` covers a late member and one killed before acknowledging. `Store::propose` gives a proposer's roots.
  - Bounds: oversized blocks refused (`TooLarge`); speculative blocks and bytes in the WAL above the committed height capped (`TooManyPending`), derived from the provisional block limits; the entry moves into the WAL append.
  - Commonware's corruption errors (WAL, boundary record, MMR, QMDB) map to `Error::Corrupt` with their context.
  - New tests: rejected blocks leave nothing durable, codec-limit round trips, torn writes inside each sync, restart before pruning, a wrong applied MMR root, a malformed WAL frame. Proof serving against the published anchor during a commit moves to PR 3.
  - Commonware check: #6030/#6031 still unreleased (latest v2026.11.0).

- 2026-12-11: #28 and #29 (S4 PR 2) merged after a round-2 re-check by Claude as advisor, because Codex's safety filter blocked it (recorded in the findings file): the red commit fails exactly the 14 named tests, the 99-block replay bound is sound, and the corruption mapping is correct. Carried forward (owner):
  - PR 3: a request for pruned or out-of-range data (CW `ElementPruned`, `RangeOutOfBounds`) is answered "not available" and never stops the node; the range is checked against the retained window before building. Small tests: the corruption classifier per variant, a boundary record with both `Metadata` copies damaged halts, a restart with exactly 99 retained WAL blocks succeeds.
  - PR 4: errors caused by peer-supplied data (such as `MissingNode` from bad pins in `init_sync`) reject the peer and retry another, never `Error::Corrupt`; sync errors are classified apart from local-store corruption, with tests.
  - Commonware check: #6030/#6031 merged upstream on 2026-12-09, not yet released (latest v2026.11.0).

- 2026-12-11: S4 PR 3a, proof formats (branch `s4/proof-formats`), red tests first (commit `966a7f0`: 15 fail against stubs):
  - `kestrel-wallet::proof`: `StateProof` (S1) and `ReceiptProof` (H1, kinds 0 and 1) in wallet-trust's byte layouts, decoded exactly within B1 (the whole input bounded first), with `encode` refusing anything past B1 so a node can check a response's size (P3). Vectors `crates/wallet/vectors/state-proof-*.json` (wallet-trust's S1 list plus Q5's one-key case) and `receipt-proof-*.json`, generated from `kestrel-execution`'s stores; expected outcomes set by construction.
  - `History::proof` checks the retained window before building and answers CW's `ElementPruned` and `RangeOutOfBounds` `Unavailable` (`expired`, "not available"), never corruption (P4).
  - Tests carried from PR 2's round 2: the corruption classifier per variant, a boundary record with both `Metadata` copies damaged halts, restart reads exactly 99 WAL blocks and halts at 100.
  - Each guard was removed once and its test went red (20 guards).
  - Flagged: `kestrel-wallet` depends on `kestrel-execution` for the HeaderV1 reader, the receipt leaf and scheme 1, the single copy until the protocol spec (owner ruling 2); `state::Encoding` is now public.
  - Commonware check: #6030/#6031 merged upstream on 2026-12-09, not yet released (latest v2026.11.0).

- 2026-12-11: Codex approved S4 PR 3a with fixes (`prompts/reviews/s4-pr3a-proof-formats-codex-findings.md`, verbatim; reviewer ran the tests). Fixed, red tests first (`7c90295`, 5 fail):
  - `ReceiptProof::verify(anchor, height)` answers a request: a valid proof for another block than the one asked for is refused (`Error::Block`);
  - `StateProof::encode` refuses what `decode` would, in both body variants: embedded branches past 122 digests, values outside 1–4,096 bytes in an absence proof's neighbour or commit;
  - receipts must be version 0x01 (decode and encode); the positive vectors are regenerated with version-1 receipts, and the receipt vectors carry the height asked for (new `receipt-proof-another-block.json`);
  - the header's 249-byte minimum is checked before its bytes are read;
  - `StateProof::verify` takes the proof by value and returns the value from its one match.
  - Each new guard was removed once and its test went red (10 guards).
  - Owner decision for PR 3b: retained headers and receipts live in Commonware's prunable archive keyed by height, written after the QMDB commit and before publication. On restart, a missing archive entry for the committed height is rewritten from the retained WAL entry; WAL pruning stays as ruled (G2 step 4). Crash tests at the new step; the archive is pruned at the retention boundary. Spec it in the storage spec first.
  - Carried to PR 3c: an end-to-end test of an `expired` reply followed by a successful request to the same node.

- 2026-12-11: #31 (S4 PR 3a) merged, with the native Windows CI job excluding `kestrel-wallet` (decision 0019; owner approved).
- 2026-12-11: nightly fuzzing and pass bars (branch `ci/nightly-fuzz-and-bars`, owner's list):
  - The nightly fuzz job was broken by setup, not by a finding (run 48614482142): the installed cargo-fuzz is a musl build and built every target for `x86_64-unknown-linux-musl`, where the sanitizers cannot link. Every command now names `x86_64-unknown-linux-gnu`; all targets are built first, so one that does not build fails the job; each run must report libFuzzer's "Done N runs" with N > 0; inputs may reach 16,456 bytes (B1's largest bound).
  - New fuzz targets `fuzz_state_proof` and `fuzz_receipt_proof` (wallet-trust B1): decode, re-encode to the same bytes, and verify so Commonware's QMDB, BMT and MMR verifiers see arbitrary input. Each ran 60 s locally from the vectors as seed corpus: 12.2 and 7.5 million runs, no crash.
  - T10/T11: `PAYMENT_P50_MS` = 500 ms is enforced in the healthy loaded runs at n = 7 and n = 13 (PR-length and nightly); elsewhere payment latency stays report-only. Measured: 416 ms at n = 7, 477 ms at n = 13 (a 23 ms margin). Lowering the bar to 400 ms fails the n = 7 run, as it should.
  - Manual nightly runs on the branch: every fuzz target builds and fuzzes (52–172 million runs each in 10 minutes, no crash). The long-simulation job's first real run was OOM-killed: its scenarios peak at 11.8 GB (T10/T11 n = 13), 6.3 GB (n = 7), 5.8 GB (T6) and 1.2 GB (T5) resident, about 25 GB in parallel on a 16 GB runner. It now runs one test at a time and passes (9 of 9, 2 h 10 min).
  - Quint evaluator download (owner, 2026-12-11): the Quint jobs fetched the Rust evaluator from GitHub at once and hit the unauthenticated rate limit (run 48867824647). Quint 0.35.0 sends no token, so a new nightly job restores the evaluator from the Actions cache (keyed on the Quint version and evaluator release) or downloads it once through Quint's own code, with four attempts 1, 2 and 3 minutes apart (`.github/scripts/fetch-quint-evaluator.sh`). The model jobs only restore it, and a missing evaluator fails as "Infrastructure failure (not a model result)" before any model runs.
  - Crypto README: the freed-memory scan was replaced by the `ZeroizeOnDrop` type checks (spec Z1).
  - Planning (decision 0025, supersedes 0018's M4 placement of revocation): the wallet ships checkpoint adoption and trust updates with revocation together in M3, both gated on C0 and F2, so no wallet depends on a checkpoint before it can process a revocation. Wallet-trust build-order table updated; the release-key tooling for trust updates moves to M3.
- 2026-12-11: #32 (nightly fuzzing, pass bars, decision 0025, Quint evaluator cache) merged by the owner.
- 2026-12-11: S4 PR 3b, the retained-block archive (branch `s4/archive`, owner's option 1):
  - Storage spec R3: a CW prunable archive (index = height, key = digest, value = header bytes and receipts, sections of 1,024 heights) holds every committed block. G2 step 4 writes and syncs it after the QMDB commit and before publication; WAL pruning is unchanged (step 5). G4 step 3: an entry above the boundary, or one at it differing from the WAL's, halts the node; a missing entry at the boundary is rewritten from the WAL. `prune_retained(b)` prunes below min(b, tip).
  - Tests first (red commit 059495b): `archive_holds_every_committed_block`, `archive_pruned_at_retention_boundary`, `restart_rewrites_missing_archive_entry`, `restart_halts_on_archive_ahead_of_boundary`, `restart_halts_on_wrong_archive_entry`, the archive classifier `archive_variants`; the crash test stops at the new step and the torn-write test tears the archive sync. Each new guard was removed in turn and a test went red.
  - Codex round 1: request changes (`prompts/reviews/s4-pr3b-archive-codex-findings.md`). Applied, tests first (red commit 5c3021d):
    - The archive's floor is a durable CW `Metadata` record. Creation writes 0, and pruning raises it before CW prunes, never lowering it. Restart requires every height from the floor through h, checked on CW's in-memory index (`next_gap`); any hole halts the node.
    - An existing entry at h must also be under the record's digest (CW `has_at`).
    - The storage configuration ID now encodes the archive's layout, so a pre-archive directory refuses to open and is recreated (no backfill). The genesis vector's `storage_config_id` changed accordingly; its roots did not.
    - Classifier: a journal blob with a malformed section name is corruption everywhere; in the archive, a value shorter than its index entry is corruption. A lookup outside the retained range returns nothing.
    - Spec: G4 states the full commit order; R3 rounds from the clamped boundary min(b, tip).
    - Tests: archive contents and nothing above the tip at every crash point and torn write, including a torn first write into a new section; a lost section with no validation marker; h's bytes under another digest; a pre-archive directory; pruning at a section-start tip, with reopen and extend; the floor never lowered. Simplified: the archive reuses the WAL's codec bounds and takes the payload by move.
    - Mutation: removing the continuity check, the digest check, the floor write on prune, the floor's monotonic guard, the creation floor or the new classifier variants each turns a test red. A separate floor-above-h check was redundant with the continuity check and was dropped.
  - Not new mechanism beyond the owner's decision: the archive is CW's; a certified block's header and receipts are kept in memory until commit, within `MAX_PENDING_BYTES`.

- 2026-12-11: #33 (S4 PR 3b, the retained-block archive) merged; the wider journal classifier (a malformed section name is corruption in every journal) accepted by the owner.
- 2026-12-11: S4 PR 3c, store-side proof inputs (branch `s4/proof-inputs`):
  - `Store::state_inputs(account)` and `Store::receipt_inputs(height)` copy a proof's inputs out of the store in one read at the published tip. The store is single-owner (reads borrow it, G2 owns it), so a read never sees a commit half done. The job owns its copies, so later commits and pruning cannot change them: nothing is pinned inside the store (spec P4 reworded from "pruning skips data a job holds"; flagged for the owner).
  - `Expired` for a height above the tip, below the archive's floor and no longer held, or whose MMR leaf is pruned. A block from the floor through the tip that the archive does not hold is corruption: an invariant check, unreachable while CW's in-memory index is right, so no test reaches it.
  - `prune_retained(b)` now prunes the history MMR below the same m (M3, R3).
  - Tests first (red commit in the PR): `receipt_inputs_at_published_tip`, `inputs_at_published_tip_across_commit` (the anchor during a commit), `prune_during_proof_job`. Each verifies the inputs as the wallet would, with CW's verifiers. Removing each new branch turns a test red, except the invariant check above.
- 2026-12-11: S4 PR 3c, Codex round 1: approve with fixes (`prompts/reviews/s4-pr3c-proof-inputs-codex-findings.md`, verbatim). Applied, failing tests first:
  - Retention pruning runs at most once per 1,024-block archive section, both stores at the section start, each only if it still holds data below it. This bounds CW's persisted-pin growth (open finding F3): with pruning requested after every block, 32 blocks left 32 pin entries before the fix and at most 9 after. A repeated call finishes a prune interrupted between the two stores. Upstream issue draft: `docs/research/cw-persisted-mmr-pins-issue.md`.
  - The spec's G2 describes exclusive store ownership, as P1 does.
  - New tests: `repeated_pruning_bounds_history_pins`; `interrupted_prune_reopens` (floor only, archive first, history first); `missing_retained_block_is_corrupt` (a test-only hook hides the archive's entry at the floor or the tip). `prune_during_proof_job` now also checks copied present and absent state proofs across pruning and later commits.
  - Simpler: kind 0 uses the block's own header as the anchor; the state proof selects the absence path from CW's `KeyNotFound`, without a separate lookup.

- 2026-12-11: #34 (S4 PR 3c, store-side proof inputs) merged.
- 2026-12-11: retention pruning once per epoch (owner's F3 decision; branch `s4/prune-cadence`):
  - storage R3 and M3: `prune_retained` rounds down to a multiple of `PRUNE_PERIOD`. That is the epoch length L from M3, so pruning runs at the epoch boundary, and 2¹⁸ heights in M2's single epoch (owner's choice over keeping everything in M2).
  - Tests first: `repeated_pruning_bounds_history_pins` now bounds pins to one per period plus one. In `archive_pruned_at_retention_boundary`, a boundary inside the first period prunes nothing.
  - Design open question 6 (daily epochs) is decided. The M3 staking spec must keep epochs at about one day when block intervals vary (Up next).
  - Wording: M2 is the friends testnet, M5 the public one.

- 2026-12-11: #35 (retention pruning once per epoch) merged.
- 2026-12-11: S4 PR 3d, the node's proof service (branch `s4/proof-service`):
  - `kestrel-node::proofs`: `Ingress` (the 128-byte frame bound, one 200-per-second CW rate limiter for all peers, `expired` against the tip and b, a queue of 64 answered `busy` when full) and `Service` (two builder tasks; the 2 s deadline checked when a builder takes a job; inputs read once under the store's read lock; the proof built in the wallet's format and verified with the wallet's own verifier before it is sent; a builder panic reaches the runtime root).
  - Owner, 2026-12-11: the store is shared behind an async read-write lock (approved). A failed self-check or an over-bound reply does not stop the node: nothing is sent, proof serving on that node is disabled with a loud alarm (`tracing` error), later requests and jobs already queued are answered `busy`, and the validator keeps validating, so a deterministic proof bug cannot stop every validator at once. Store errors while reading inputs still stop the node (P5). Test first: `self_check_failure_disables_proof_service` replaces `self_check_failure_halts`.
  - Codex round 1 (run locally with the Codex CLI, read-only; `prompts/reviews/s4-pr3d-proof-service-codex-findings.md`): two Highs decided by the owner (2026-12-12) and applied test-first: the disabled flag is re-checked just before sending (no lock), and a store error stops both builders before `run` returns. Mediums and Lows: a backwards clock counts as late; P5 wording; a stale comment; `build::halt` renamed `refuse`.
  - Typed requests and replies: the frames wait for their own spec (owner, 2026-12-11), drafted in parallel. The transport (CW authenticated p2p, with its frame bound and channel backlog) waits for S3.
  - `kestrel-execution` gains a `test-utils` feature exporting `store::testing` (the store's fixtures, moved). Fixture receipts now start with the provisional receipt's version byte, so the wallet's encoder accepts them.
  - Tests first (red commit): 12 tests, including `expired_then_success_same_node`, `state_proof_matches_served_header` (requests while blocks commit), `self_check_failure_halts` and `proof_task_panic_exits_process`. Removing each guard turns a test red. One test was strengthened after red: the self-check tests altered the receipt's version byte, which the encoder refuses first, so they now alter a later byte.

- 2026-12-12: proof request and reply frames (#37, spec draft, decision 0026, stacked on #36). Codex round 1 (run locally, read-only; `prompts/reviews/proof-frames-spec-codex-findings.md`) found three Highs and three Mediums. All were decided by the owner and applied:
  - exact reply matching, by peer and `id`, then account or (height, index). `ReceiptProof::verify` now takes the requested index, test first (`receipt_proof_for_other_index_rejected`), and the node's self-check passes it.
  - one fixed reply cap, `REPLY_MAX` = 512 KiB, for 127 members and the largest proof, checked before decoding. CW's network message limit is at least the largest message of any kind.
  - the bundle is omitted only for the anchor the request named. A terminal anchor's bundle carries its committee record.
  - duplicate and late replies are dropped. P2's drops and `invalid` answers are stated exactly.

- 2026-12-12: S4 PR 3e, proof frames at ingress (branch `s4/proof-frames-code`). The failing tests came first.
  - **Wallet:** `kestrel-wallet::frame` holds the request and reply codecs. Requests are exactly 70 or 50 bytes. A frame with no `id` to answer is dropped, and any other malformed frame is answered `invalid`. Replies have one fixed cap, `REPLY_MAX` = 512 KiB, checked before anything is read; each length field is checked against its bound before its bytes are read. `Outstanding` matches each reply to its request by peer and `id`, then by account, or by height and receipt index, and drops duplicate and late replies.
  - **Node:** `Ingress::receive` decodes request frames at ingress (P2). `Ingress::reply_frame` leaves the bundle out only for the anchor the request named. A reply over its bound disables proof serving (P5).
  - **Vectors and fuzzing:** vectors are in `vectors/proof-frames.json`. Fuzz targets `fuzz_proof_request` and `fuzz_proof_reply` ran clean locally, about 18 million and 15 million inputs.
  - **Codex round 1** (`prompts/reviews/s4-pr3e-proof-frames-codex-findings.md`) found one High: the disabled flag was checked before the anchor lookup and encoding. It is now checked just before sending, per the owner's #36 decision. Two Mediums and a Low were also applied: the committee record is sent exactly for a terminal anchor, the vectors pair each proof with its own anchor, and the status test was fixed. All four were applied test-first.
  - **Codex round 2** confirmed the fixes. It found one Medium, now fixed: queued statuses also go out as `busy` once serving is disabled. Two Lows on test coverage were also applied, test-first.

- 2026-12-12: S4 PR 4a, state sync (Y1; branch `s4/sync`). PR 4 is split in three so each PR keeps to one concern: 4a state, 4b history and backfill (Y2, Y3), 4c young chains and T13 (Y4).
  - **What it does:** `State::sync` checks a peer's offer against the header: scheme 1, the witness, the range's alignment and the last commit. It then runs CW's sync through a fetch window, with per-request timeouts, 3 retries per peer, at most 8 peers and a per-response bound, and installs only on root equality.
  - **Spec correction, owner approval pending:** the test that interrupts a sync and resumes it stalled, because the window measured its prefix from s while a resumed engine starts past it. Y1.3 now measures from the engine's lowest request. New Y1.5 states the peer rules.
  - **Window check:** a greedy peer that holds the engine's tip and answers everything else at once with short batches is held to 8,192 buffered operations. Without the window it buffered 34,251, over the 12,288 cap.
  - **Codex round 1:** one High and three Mediums, all fixed test-first.
    - High: a peer holding back the boundary request let a fresh sync buffer 35,276 operations (measured at the peer). The prefix is now s while the boundary is outstanding.
    - Mediums: `OP_MAX` now counts the update's next key; the window refuses wrong-kind and over-long responses before counting them; local storage errors and a failed cleanup stop the sync instead of dropping the peer; Y1.5 now says when verified operations are reused.
    - The spec corrections join the pending Y1 approval.
  - **Codex round 2:** approve with fixes. The Medium (the test's buffer measure) is fixed with a peer-side upper bound and a control without the window: 8,224 operations with it, 35,275 without, against a cap of 12,288. Two spec-wording Lows are fixed.

- 2026-12-12: S4 PR 4b, history and backfill (Y2, Y3 headers and receipts; branch `s4/sync-history`, stacked on 4a).
  - **History:** `History::sync` builds the history MMR from a peer's pins at b and the verified digests, and checks X's leaf count and root. Bad pins drop the peer and are never corruption: CW refuses a wrong count, and a wrong value gives a wrong root.
  - **Backfill:** `Backfill` checks responses of 1 to 256 blocks newest first, hung from X by parent digests, with their receipts roots.
  - **Not built here:**
    - Writing the synced pieces into a `Store` that G4 opens ("activation") is not specified yet: G4 needs block X in the WAL, and X's changes cannot be verified. It is an owner decision before 4c.
    - The finalizations' backfill needs marshal's finalization store, so it is proposed for M1's node wiring.
  - **Codex round 1:** one High, one Medium and one Low, all fixed test-first.
    - High: an earlier sync's held peak could hide a wrong pin of the right count. Nothing is reused now: the MMR is destroyed and rebuilt from the pins.
    - Medium: the pin count is checked before storage is touched, so CW's errors are local.
    - Low: each header's height is checked.
  - **Codex round 2:** three Mediums and one Low, all fixed test-first. Genesis goes through `init_sync` and the same rebuild as every sync; the node's own b, height and digest count are checked before CW; Y3's wording names X.
  - **Codex round 3:** approve with fixes, three Lows, all fixed. The digest iterator is fused; the spec wording is exact; a regression builds the round-2 state (a durable boundary ahead of the journal) and fails on the round-1 code.

- 2026-12-12: S4 PR 4c, the sync handover (Y5) and young chains (Y4); branch `s4/sync-activate`, stacked on 4b. The owner chose option A and approved moving the finalizations' backfill to M1 (decision 0027).
  - **`Handover`:** `begin` refuses a directory that opens, and resumes the archive's held run only if it is this X's and b's. `backfill` writes each verified response, synced. `finish` then:
    1. builds the history from the pins and the archive, plus X's leaf;
    2. writes X's synced boundary entry, the boundary record, and the configuration ID last;
    3. opens the store through G4.
  - **WAL entry kind:** 0 for a certified block, 1 for a synced boundary entry with no changes. G4 never re-applies a synced entry, one above the boundary is corruption, and so is an unknown kind. The configuration ID now covers the entry's layout, so the genesis vector's ID changed; its roots did not.
  - **Y1.4:** `State::sync` no longer records the configuration ID.
  - **Tests:**
    - a crash after each handover step restarts and either redoes the handover, reusing the held run, or opens;
    - leftovers from another X, a lower b or a hole are not reused;
    - the node's own mistakes are refused;
    - bad peers are dropped and the handover goes on;
    - Y4 hands over with b = 0, no pins and a pruned peer.
  - **Mutation checks:** removing any guard turns a test red. A redundant height check, and an explicit sync of the state before the ID (CW's state sync already leaves it durable), were dropped.
  - **Codex round 1:** asked for changes: one High, two Mediums and a Low, all fixed test-first.
    - High: `finish` could write the ID over a directory whose state had been synced under another prefix. It now refuses another layout or state prefix before writing anything.
    - Medium: the WAL is always replaced whole, empty leftover sections included.
    - Medium: the history digests are streamed from the archive in chunks of 4,096, with the pins checked first. No new limit was needed.
    - Low: the fixture commits X + 2 and checks that X's WAL section is pruned.
    - Added: torn writes inside every step, X redelivered through G5, and a refused response with a valid prefix.
  - **Codex round 2:** asked for changes: one High, two Mediums and a Low. The High and the WAL Medium are fixed test-first, and the Low is fixed; the span Medium is answered.
    - High: checking the prefix was not a binding, since two storage roots can share a prefix. The handover now syncs the state itself, with its own context and layout, and `finish(pins)` takes no state or layout. The prefix check is gone.
    - Medium: the WAL partition is removed unread, so an undecodable leftover frame no longer blocks every retry.
    - Medium (answered): b is R3's retention boundary from the runtime, so the archive and history hold no more than R3 keeps on every node. A cap in blocks would be a new limit, for the owner to decide.
    - Low: `HistorySync::append` applies any slice in MMR batches of at most 4,096.
  - **Codex round 3:** approved with two Low spec wording fixes, both applied: Y5.5 records the root Y1 verified, and the WAL failure row is scoped to G4's reads.
  - **The handover's memory (owner, 2026-12-12; Codex rounds 4 and 5):**
    - **Where the blocks live:** headers and receipts are on disk in the archive, and the history's nodes on disk in its journal.
    - **What grows with the span:**
      - CW's archive index: 32–48 bytes per block, and 64 while its key table doubles;
      - a cost per open file.
    - **What stays bounded:** one backfill response, one history chunk, the unsynced MMR nodes and the page caches.
    - **The bound (Y5 step 8):** requested heap for the archive and history work below 64 MiB + 96 bytes per block of the larger of this and an earlier attempt's span.
    - **Excluded:** all of QMDB's memory for the state (Y1's buffers, its index, bitmap, grafted tree and their rebuild scratch), which grows with accounts and retained operations, not the span.
    - **The cap:** the span is capped at `SPAN_MAX` = 2²² blocks, so that work stays under 448 MiB.
    - **The test:** `handover_memory_is_bounded` measures this on Linux over real files, phase by phase, with a spin-locked counting allocator. It runs four cases:
      - a span of 32,768 blocks;
      - a span of 98,560 blocks, whose two oldest responses are full and whose last response's first block doubles CW's key table;
      - a resumed run;
      - a smaller retry.
      Every peak is at most 21.7 MB, against a bound of at least 67 MB. A finish that buffers every digest fails the history check: 33 bytes per block, against a limit of 8.
- 2026-12-12: #42 (S4 PR 4c) merged after green CI (owner).
- 2026-12-12: #43 (S4 PR 4c2) merged (owner).
- 2026-12-12: S4 PR 4c3, the staging marker and F4's remaining files (branch `s4/staging-marker`, after #43). Owner decisions of 2026-12-12 on #43:
  - **Staging marker (Y5 step 0):** `Handover::begin` reads the configuration ID an unfinished handover was written under, key 1 beside the ID in the configuration partition. If it is missing or stale, every partition a handover writes is removed whole and unread, then the marker is written and synced before any other write. Leftovers are therefore reused only under the format that wrote them, and the operator's wipe before an upgrade mid-sync is gone (spec, M2 note). The storage format version becomes 2.
  - **F4:** the history journal's blob and the state log's section grow from 4,096 to 65,536 items. The configuration ID changes; existing directories are recreated (pre-launch). Tests keep 4,096 per file, as they keep 4-height archive sections, so pruning across files is exercised. A failed state-sync attempt now refetches at most two 65,536-operation sections, the ones CW has not yet fsynced.
  - **Codex round 1:** request changes; all fixed test-first (`prompts/reviews/s4-pr4c3-marker-codex-findings.md`):
    - High: CW's `Metadata` falls back to its older copy when the newer fails its checksum, and after a handover the older copy held only the marker, so one damaged copy plus an upgrade would have wiped a working store. Every write to the configuration partition is now synced twice, so both copies hold it; both damaged is `Corrupt`.
    - Medium: data with no marker are refused (`NotFresh`), never removed; the stale marker's partition is removed last. This narrows the owner's "missing marker means destroy" (decision 0029).
    - Medium: creation refuses any staging marker, and `State::sync` another binary's, before opening a store.
    - Medium: the tests seed CW's legacy partitions, show store by store that the garbage would stop an opener, and check that a failed removal or marker write leaves a retry that removes everything.
    - Low: tests use 4,096-node history blobs, so the prune test removes a blob.
  - **Codex round 2:** request changes; fixed test-first:
    - High: a stop between the ID's two syncs left one copy without it, and a store reopened from the other copy could still be wiped after damage to that copy. Every read of the configuration partition that finds a key now syncs twice first, which with CW's full rewrite after `init` puts the adopted map in both copies. Decision 0029 lists the one remaining window, damage before any read, and why each state it can show is safe.
    - Medium: a marker left in one copy by a failed second sync is rewritten to both by the retry's read, before any data.
    - Medium (tests): seeded removal and sync faults check that data are never left without a marker (the config-first order fails it), and unmarked data are refused in each of the 16 partitions.
    - Medium and Low (spec): Y1.5 restores what a retry loses and cites CW for the two-section tail; Q1 and Y5 restore durable removals, durable stores before the ID and the same-format redo split.
  - **Codex round 3:** no High. Test and wording findings are fixed: a marker repaired at `begin` itself, the creation window, a remove-fault test that is strict about the stale marker, and a sync-fault test. `State::sync` is now the handover's alone.
  - **Owner decisions (2026-12-12, on #45):** both round-3 double-fault windows are accepted, since each ends in a stop or a refusal, never a wrong open; there is no copy-aware read of CW's copies, and 4c3's Codex rounds are done. The narrowing is accepted: a missing marker with data present is `NotFresh`, never destroyed. Decision 0029 records both.
    - A stop that tears the read's rewrite, followed by damage to the one good copy, stops the node as corruption.
    - A creation stopped between its ID's syncs, with that copy damaged, is refused rather than reopened.
  - **Spec style (owner, 2026-12-12):** Y5, Q1 and Y1.5 are trimmed to rules and their tests; Y5's rationale moved to decision 0029.
- 2026-12-12: S4 PR 4d, T13 and serving a sync (branch `s4/t13-sync`, stacked on 4c3):
  - **Y6 (spec):** a member serves a sync from its committed stores, read under the store's shared lock. `Store::sync_offer` gives the published tip's header and its offer. `State` and `Store` are CW sync `Source`s, so the node's shared store serves through CW's own lock and option wrappers, and keeps serving X's operations after committing past X. Red, then green: `served_offer_syncs_while_the_member_commits`.
  - **T13 (`sim/` `s4_sync_from_empty.rs`):** seven members execute the chain and share their stores as the node does. An empty node hands over to member 0's tip X = 72, with b = 49.
    - Killed mid-state-sync and mid-backfill, it resumes, reusing its held run; the state sync refetches at most its range.
    - It refuses a wrong r, a bad witness, an unaligned start, a bad last commit, a broken header chain and wrong pins; one-operation batches only slow it.
    - It opens at X with the members' blocks b … X, and serves a kind-1 receipt proof and a tip state proof through the node's proof service that the wallet verifies. `sim` now depends on `kestrel-node` and `kestrel-wallet` (path crates only).
  - **Codex round 1:** request changes; fixed (`prompts/reviews/s4-pr4d-t13-codex-findings.md`).
    - Medium (behaviour): every served batch is cut to `FETCH_BATCH`. The request queue and serving deadline come with M1's wiring.
    - Medium (tests): T13 requires each rejection's exact reason, compares the history root and leaf count and every member's blocks, and bounds the state sync's refetch after the kill. Its 190-operation journal lies within the undurable tail Y1.5 lets CW lose, so reuse is left to `sync_resumes_after_interruption`.
  - **Codex round 2:** approve with fixes; no High or behaviour-changing Medium, so the rounds end. Applied: T13 counts the boundary operation and checks that the second restart reuses the synced state; Y6 states when a historical request stays serviceable and both reply limits; a pruned member (s > 0) serves while committing (`pruned_offer_syncs_while_the_member_commits`).
  - **Found by T13:** the sim's synthetic receipts had no version byte, so the node's own check refused their proofs (P5) and dropped the reply. The fixture now writes the wallet's version byte, as the execution crate's fixtures do.
- 2026-12-13: owner decisions on 2c1 after Codex round 2. (A): the body is checked against the header once, at entry, and the digest is the only identity afterwards. Decision 0034 keeps no rebuild cap: verify at the pin that every rebuilt ancestor is notarized and cite it in 0034, add a metric and a log alarm for rebuild depth, and a sim test of a long run without finalization that records the peak depth and memory.
- 2026-12-13: owner decisions while building 2c1. R3 keeps G5's acknowledgement window: b is lowered to at most tip − 4, not tip − 1. The kind-0 WAL entry keeps the header bytes rather than the whole protocol block, and the kind-1 entry gains X's verified finalization (2c2).
- 2026-12-13: M1 PR 2b (#60) merged: transfer validity, effects, fees and receipts (V1, V3–V6, E, F1). Codex approved it with fixes in round 1, all applied (`prompts/reviews/m1-pr2b-codex-findings.md`).
- 2026-12-13: tagged state keys (#59) and M1 PR 2a (#58) merged:
  - #59, the fix for Codex's High on 2a. A balance leaf under the raw account hash could sit at another account's key-record key, so one transfer could halt every validator. Owner rule: every state key is `H(tag, …)`, one tag per record kind, and no raw keys; M3's staking records follow it (execution A2, decision 0035). Codex approved it in round 1.
  - #58 (2a): the account records (A1), the genesis state and header, and W1 at genesis. `Store::create` decodes the genesis body before touching storage, and CI job `release_has_no_test_utils` is D-3's guard. Codex rejected round 1 (two Highs, a Medium) and approved round 2, all fixes applied.
  - #58 was merged into #59's branch by mistake (`136e10f`), so #59's merge into main (`fc4f668`) carries 2a too. Its CI passed in #58 and again on #59's branch before the merge.
- 2026-12-13: M1 PR 1, the protocol crate, merged in four PRs (plan `docs/superpowers/plans/2026-12-12-m1-pr1-protocol-crate.md`):
  - 1a (#53): the HeaderV1 reader, the receipt leaf and scheme 1 move into `kestrel-protocol`, with no change in behaviour, and the CI check `protocol_has_no_storage` is added;
  - 1b (#54): the transaction (P1–P3);
  - 1c (#55): M1's header, the block, `tx_root`, `context_digest` and the limits (P1, P2, P4), and `canonical_context` in `kestrel-consensus`;
  - 1d (#56): the genesis body and chain ID (P5's body items).
  - Codex used 2 of 3 rounds each on 1b, 1c and 1d, with no High; reviews in `prompts/reviews/m1-pr1*-codex-findings.md`. The owner approved fuzz seeds.
- 2026-12-12: #50 (M1's specs) and Patch 6 (#52, decision 0033 PR 0: below marshal's prune floor a verified write fails) merged.
- 2026-12-12: owner decisions on PR #50 (decisions 0033, 0034):
  - unfinalized blocks live in marshal's cache, as Commonware and alto do, so storage G1 writes nothing durable;
  - the devnet waits for S3 with no hard-rule exceptions;
  - the clock pause is narrowed to clock-dependent votes;
  - the fees are testnet placeholders, revisited in M3;
  - account deletion and key changes are decided in M3;
  - the signer and consensus specs are approved (signer O1 stays open).
- 2026-12-12: S5 part 1 merged (#49). The owner approved M1's goal, with guardrails: no batches spec (M6), lean specs, and a network spec limited to what M1 needs (decision 0033).
- 2026-12-12: S5 part 1, the flush-latency and power-loss checks before M1 (branch `s5/power-loss-checks`, stacked on F5; decision 0032, signer spec P1–P3):
  - **P1, T1 by power loss** (`s5_power_loss_at_every_flush_point`): one member at a time halts at each flush point and, within 1 ms, loses power alone while the others run on. 9 cases, all a safe restart.
    - The points are the vote journal's sync (before and after) and the block store's write and sync. The member's write in flight is lost, kept as its first half, or kept as its even bytes, wherever a write is in flight. Its storage is checked byte for byte before it rejoins. Before a sync, what it would have made durable is torn: for the journal, the net difference between the durable and the completed-sync images. After a sync, what it made durable must survive. At each journal tear, CW's replay with the voter's configuration returned the same entries as the durable image (23 or 24), one fewer than the completed-sync image's replay, which extends it, and including every vote the member had sent, by view, kind and proposal. The block store has no reader, so a torn block checks a rejoin with it present.
    - Checked in every case, across the loss: no honest D4 conflict, and one chain. B3 is judged against the blocks that survived. Finality resumes, and every member finalizes a view at least 100 numbers past the latest vote at the rejoin (skipped views count).
    - Each member's first vote above its latest sent or recovered journal view came 60 ms to 3.7 s after its start, timed at the vote tap.
  - **P2, T4** (`s5_whole_committee_power_loss`): the whole committee loses power at a random moment, through CW's crash with each retention policy (a tear depends on the moment, so only P1 guarantees one). It restarts together (no added stagger; each start waits about 10 ms for its network registration) or one by one over 10 s. 6 cases, all a safe restart.
    - Each member's first new vote came 63 ms to 1.2 s after its own start together, and 65 ms to 4.2 s staggered.
    - Target: 10 s in the design. The simulation charges no CPU time, and the Linux and WSL2 restart measurement is the rest of S5.
  - **P3, A2's flush latency** (`measure::flush`): 20 runs of 64 × (append 4 KiB, sync) on the development host's consumer SSD (btrfs, QLC, after a day of sustained writes).
    - Every run's nearest-rank p99, its maximum, was within 30 ms. Per-run p99 ranged from 9.9 to 25.8 ms; across all 1,280 pairs, p50 was 10.9 ms.
    - The margin is narrow on this drive. Hosts under WSL2 and the friends' machines are measured with the rest of S5.
  - **Waits for M1:** T1's rows for the signer record (K3, K5, K6) and the handoff (K0) run once the signer exists.
- 2026-12-12: F5's fix, the store prunes its state log (branch `s4/state-prune`, stacked on PR 5; owner decision of 2026-12-12, decision 0031):
  - **The fix:** each period's prune in `prune_retained` prunes the state first, to QMDB's sync boundary (its inactivity floor rounded down to a bitmap chunk). Then it prunes the archive and the history. A prune stopped part-way is completed by the next call. This is QMDB's own pruning on the existing schedule, with no new mechanism (storage spec Q8).
  - **Tests, written first:**
    - `state_log_bounded_across_periods` failed with 8,980 operations held, against a bound of 5,121, and passes now. It checks one state prune a period, the exact section-aligned start, and at most 3n + one section held. A certified child is pending at each prune.
    - `interrupted_prune_reopens` covers the new order's stop points, with a child replayed from the WAL.
    - `served_request_refused_after_state_prune` pins Y6's refusal.
  - **Re-measured at 10⁶ accounts, in RAM:** one committed state opens in 21.0 s as built and 12.7 s after QMDB's prune, the call the store now makes each period, with no page swapped out. Its log drops from 89 sections to 40. M-4 prunes a standalone state, not through the store.
  - **Between prunes** the log still grows by a period's operations, about 36 GB at the simulation's loaded 300 payments a second (decision 0031).
  - **Codex round 1:** approve with fixes. Its two Mediums were test-only and its Low was wording; all are applied (`prompts/reviews/s4-f5-state-prune-codex-findings.md`).
- 2026-12-12: S4 PR 5, the measurements S4 reports (branch `s4/pass-bar`, stacked on 4d). Owner decisions of 2026-12-12 (decision 0030):
  - T1's bytes come from signed fixtures; live T1 is M3's.
  - QMDB's resident memory is measured at 10⁶ accounts.
  - 10⁷ accounts is not run, since no pass bar needs it.

  The measurements are ignored tests in `sim/src/measure/`, run by hand in the dev profile, where dependencies are at opt-level 2. The wallet verifies every proof whose size is reported, and T1's replies; M-4's timed proofs are built and discarded. Results:
  - **State proofs:** the largest of 1,000. The estimates were 1.7 KB with keys stored apart and 3.1 KB with keys in the leaf.

    | Accounts | Keys stored apart: balance, absence | Keys in the leaf: balance, absence |
    | --- | --- | --- |
    | 10⁴ | 724 B, 2,131 B | 2,099 B, 2,130 B |
    | 10⁶ | 983 B, 2,390 B | 2,358 B, 2,389 B |

    - An absence proof carries a neighbouring record, often a 1,408-byte key record.
    - From 10⁴ to 10⁶ accounts, a balance proof grew by about 8 digests, about one per doubling of operations. So 10⁷ would add about 4 more; this is an estimate, not a measurement.
  - **T1, seven-epoch fixture totals:** the checkpoint is 7 epochs, about 7 days, before the latest header, one epoch more than T1's 6 days for margin. The fixtures use equal-weight minimum quorums, fixed-width headers and the largest of 100 sampled proofs. Each proof case's total is under 1 MB at 20 members, and the wallet verifies each reply against the header it carries. Live T1 is M3's.
    - A balance: 187,439 B at 7 members, 476,415 B at 19 and 507,119 B at 20.
    - An absence adds 1,407 B.
    - Quorum finalizations are 12,539 B at 7 and 34,897 B at 20, as estimated.
  - **Kind-1 receipt proof**, with the longest BMT branch and a 249-byte header: 1,619 B (28 MMR digests) for the oldest block of a 7-day-old chain. At most 2,067 B (42 digests) for any anchor below 2²² blocks. The estimate was 2.0 KB.
  - **10⁶ accounts, keys stored apart (2 × 10⁶ records), in RAM on tmpfs** (owner, 2026-12-12: the result is the in-RAM run). Swap (zram) was on. The run fails if `pswpin` or `pswpout` moves, or if any file is not wholly resident at the start and end of each phase; neither happened. Sizes are logical file lengths.
    - **Resident memory:** 14 MiB before opening. A restart peaks at 120 MiB as built and 111 MiB once pruned. Proving peaks at 112 MiB, and the near-cap batch at 135 MiB. The measured QMDB workload alone does not decide between 8 and 16 GB; M1 measures the whole node.
    - **Warm proof build:** for a balance, a median of 0.12 ms, with p99 0.14 ms and max 0.15 ms. For an absence: 0.12, 0.15 and 0.15 ms.
    - **Near-cap batch**, on the pruned state after 100 ordinary blocks: G1's largest change and receipt counts (1,465 changes and 403 receipts), with 1,413 new key records, in a block entry of 2,095,843 of 2,097,152 bytes. QMDB staging and application take 50.4 ms (43.3 ms in the previous run).
    - **Disk:** 4,410 MiB as built, in 89 state log sections (178 files). After QMDB's prune of the same state: 1,965 MiB, in 40 sections (80 files).
    - **Restart of one committed state:** opens in 20.8 s as built and 12.6 s after QMDB's prune (20.9 s and 12.8 s in the previous run). An earlier run in RAM, without the swap check and with other work running, took 28.0 s and 18.1 s.
    - **Log growth:** 911 bytes per balance update over 14,998 updates on the pruned state, all of it in the state log. The store never prunes the log (F5).
  - **Earlier drive runs:** one consumer SSD, degrading under sustained writes; these are not a pass bar.
    - **Restart:** one committed state opened in 112.1 s as built and 74.2 s after pruning, with none of its files in the page cache. The day's first run, on other snapshots, opened in 75.0 s and 57.8 s.
    - **Proofs, page-cache cold with QMDB open:** a median of 1.34 ms, with max 2.66 ms. Warm, the median is 0.70 ms.
    - **The near-cap batch:** 75.5 ms.
  - **Limits table:** every value is kept. S4's proof-timing measurements cover serial state-proof builds; M1 measures queueing, receipt jobs and concurrency with the whole node.
  - **Codex round 1:** request changes; no High. Six Mediums and a Low, all in the measurements and their wording, were fixed and re-measured (`prompts/reviews/s4-pr5-measurements-codex-findings.md`):
    - T1's replies verify;
    - the receipt proof takes its longest branch;
    - each cold proof follows its own checked eviction;
    - the block is within G1;
    - F5 compares one state, and counts the state log alone;
    - the Limits claim is narrowed;
    - T1's label is corrected.
- 2026-12-12: S4 PR 4c2, retention bounds (branch `s4/retention-bounds`, after 4c). Owner decisions of 2026-12-12:
  - **Retention cap (R3):** `prune_retained` raises the retention rule's b so a node keeps at most `SPAN_MAX` heights, and returns `Retention { b, capped }` for the node's alarm (wired in M1). `retention(b, tip)` is the same cap, which a syncing node applies at X, so its span at any honest node's tip is within `SPAN_MAX`. Wallet-trust RT1 notes the cap.
  - **Archive sections (F4):** 1,024 → 65,536 heights, a divisor of M2's pruning period. Under the cap the archive needs at most 136 files, against about 5,200 before. The handover's memory test still passes: the open store's index grows about 56 bytes per block.
  - **Configuration ID:** it now encodes the archive's section, the history journal's blob, the state log's section, each paged journal's page size, whether compression is on, the bounds stored frames are read and replayed with, the boundary record's layout, and a storage format version (1) for anything else stored or read back that no field derives from the code; a directory read or decoded with other values would be misread or refused frame by frame. G4 refuses a floor above h − 1. The genesis vector's ID changes; existing directories are recreated (pre-launch).
  - **The tip's parent is always kept (Codex round 2):** after a halt longer than the window, b would be X itself and a syncing node's history range empty. `retention` lowers b to the tip's parent, and `begin` refuses b ≥ X.height above genesis.
  - Tests: `retention_capped_at_span_max`, `prune_retained_applies_the_cap` (red in `248db20`, `0032965`, `b61fc64`, `9119630`), `archive_pruned_to_the_tips_parent`, `restart_halts_on_floor_at_h`, and `qmdb_config_pinned` extended. Codex rounds 1–5 asked for changes and round 6 approved with fixes; all findings are fixed (`prompts/reviews/s4-pr4c2-retention-codex-findings.md`), except the staging format marker, which is an owner question.
- 2026-12-13: M1 PR 2, the ledger, complete (plan `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`; approved by the owner on 2026-12-13 with decisions D-3, D-4 and D-5, and D-3's CI guard). Tagged state keys (#59), 2a (#58) and 2b (#60) are merged. 2c is split in two. 2c1 (#61, merged 2026-12-13) makes certification write nothing: executed states are a 32-entry memory cache rebuilt from ancestry, blocks commit only through G5's delivery with the WAL entry written at G2 step 1, and restart takes nothing from consensus. It took three Codex rounds; the genesis High and Medium of its round 3 are closed in 2d1 (Open findings). 2c1b (#62, merged 2026-12-13) verifies decision 2's rebuild-depth bound at the pin and measures it. Codex rejected its one round with two Highs; the owner had the fixes applied with no further round and kept no certification cap. The memory is open finding F6. 2c2 (#63, merged 2026-12-13) fixes the WAL entry's format (decision 0036): kind 1 carries X's finalization, read with CW's own decoder. F6's O2 (#64, `m1/o2-certified-path`; decision 0037) keeps the path to the block the newest certification executed in G1's cache, so a block on it executes alone, and measures the memory for the empty-block rule's K. Codex used its 3 rounds with no High; merged 2026-12-13. 2d is split in three. 2d1 (#66, `m1/pr2d-block-validity`) checks and executes real blocks. `Store::certify(chain, bytes, ancestry)` and `deliver(chain, bytes)` read a block's header first, bind it before any lookup by digest (its chain ID, `tx_root`, and `context_digest`, or no context bytes at genesis), run BV1 against its parent's header, and execute it with the ledger. Ancestry is read for headers alone and bound as it executes. The leader comes from the pinned `RoundRobin` (`kestrel_consensus::leader`), and a finalized block that fails is corruption (BV3). The stand-in body hash is gone, and the executed-block forms (`certify_executed`, `deliver_executed`, `create_executed`) sit behind `test-utils` (D-3). Each cached block also keeps its executed form for its WAL entry. `Chain::of` takes the genesis body's bytes, so each member has exactly one payout. Codex used its 3 rounds: round 1 rejected it (one High, three Mediums), round 2 approved with one fix, round 3 approved with documentation fixes; every fix is test-first. Merged 2026-12-13. 2d2 (#67, `m1/pr2d2-recent`, stacked on 2d1) adds V2 by D-5's walk: from the block's parent through this call's executed blocks, the cache and the archive, until every `recent` is found or an ancestor leaves the 600,000 ms window. A committed ancestor in the window that the archive lacks is corruption, which storage R3 now keeps itself: the owner chose (2026-12-13) to enforce V2's floor, so `retention`, `prune_retained` and `Handover::begin` keep the 12,000 heights below the tip under `Kept::V2`, a smaller window exists only in unit tests and under `test-utils` (`Kept::for_tests`), and storage format version 3 refuses a directory pruned under the older window (#69). Codex: round 1 approved with fixes (two Mediums, two Lows), round 2 approved with two documentation Lows; all applied test-first, no further round; merged. 2d3 (#68, `m1/pr2d3-stall`, stacked on 2d2) adds the stall-and-recover sim run `m1_stall_recover`: every coded member certifies through its own store and pays 33 ms of simulated time per block its store executes (owner pre-approved 2026-12-13: sim-only, sized from decision 0037's 1.06 s for 32 near-cap blocks). Finalize votes are dropped for 2 minutes (5 nightly), and one member is killed a minute in and restarted 10 s later.
  - **Measured (2 min, seed 0x2d3):** 267 blocks certified above the frozen height. Only the restarted member's store rebuilt: 181 ancestors executed again, about 6 s charged, past the 1.5 s certification timeout. The six members that stayed up never executed more than one block per certification (O2). After the lift, a member committed within 0.9 s, the six reached the stall's last block with the reference's headers within 1.1 s, and the restarted one within 22 s.
  - **5 minutes (nightly, seed 0x2d4):** 527 blocks; the restarted member's rebuild 182 deep; first commit 1.5 s, the six at the stall's last block 1.9 s, the restarted one 72 s after the lift.
  - **The restarted member's slow catch-up is CW's, not the store's:** with no store certification and no charge, it lags the same way (view 536 against 950 at the 5-minute lift) and commits nothing for 60 s after it. So the run requires the members that stayed up within 60 s, and the restarted one within 5 minutes.
  - **Memory:** the process's resident memory (3.0 GB at the 2-minute stall's end, 5.3 GB at the 5-minute one) is the harness's: a run without store certification holds the same. The store's share is `rebuild_memory`'s (decision 0037).
  - **Harness findings:** reading marshal's ancestry stream down to the committed block on every verification cost about 4 ms of simulated time per ancestor, and finalization did not resume within 60 s of the lift; a node reads it only as far as its store lacks state (AP5), and PR 6's node must too. Codex (1 round, the budget) found the store's work could die with the verification that spawned it, since the runtime aborts a task's descendants; each member now has one long-lived worker, and the oracle is an actor.
  - **Codex:** its one round rejected it with two Highs in the harness, both fixed test-first; no round was left, and the owner merged it. 2e (#71, `m1/pr2e-genesis-vector`) moves the genesis context and coding commitment into `kestrel_consensus::genesis` (the sim now uses it: one owner) and adds P5's full vector `crates/execution/vectors/protocol-genesis-full.json` (`genesis_vector_matches`): a 512-account genesis, its chain ID, header and coding commitment, a valid first child, and one rejection per P5 item. Codex: round 1 approved with fixes (two Mediums, a Low), round 2 with two Lows; all applied test-first, no further round; merged 2026-12-13. #69 merged too; the owner kept its Codex round-2 Medium as is: no release-only G4 check of the archive floor (2026-12-13). With them, M1 PR 2 is complete.
- 2026-12-13: M1 PR 3 complete: M1 PR 3, the recent-block index and block building (plan `docs/superpowers/plans/2026-12-13-m1-pr3-recent-index-and-building.md`; approved by the owner on 2026-12-13 with D-1 to D-3 and K = 256, recorded in decision 0038; #72). Three stacked PRs. 3a (`m1/pr3a-recent-index`): V2's walk reads an in-memory index of the committed headers of the last 12,000 heights (digest, parent, `timestamp_ms`), extended at commit and rebuilt at open from the retained archive; D-5's archive walk is deleted, and `kestrel_protocol::header::Header` gains `timestamp_ms`. Rules: one added (the index's link check, which replaces the walk's per-ancestor header check), one removed (the archive walk). Codex: round 1 approved with fixes (two Mediums, two Lows): `OffsetOverflow` from the archive is corruption, the walk starts from the bound parent link, and the crash matrix checks the index; the second Medium is CW's (F7). Round 2 approved with three Lows, applied or answered with no further round. 3b (`m1/pr3b-builder`, stacked on 3a): BP2's builder `Store::build`. `ledger::order::Order` gives BP2's order, the ledger's `execute` becomes `Execution` (`new`, `push`, `finish`) so that the builder skips refused transactions on the same code path, V2's walk also gives the builder its window, and the built bytes are certified by the store before they are returned (D-3). Rules: none added (BP2 exists), none removed. Codex round 1 approved with fixes (two Mediums, two Lows): the tip-sum check moved into `apply` after its reads, so a corrupt record behind an overflowing tip still stops the node and the verdicts equal the old code's; the pool's bound is T5's, which PR 4 must pass to `build` (carried requirement). Round 2 approved with one Low (a direct test that a refused `push` changes nothing), applied with no further round. 3c (`m1/pr3c-time-and-empty`, stacked on 3b): BP1's `kestrel_node::propose::timestamp`, which waits on the runtime's timer for the parent's time plus 50 ms, and F6's BP3 in `Store::build`: past `EMPTY_PAST` (K = 256) heights above the committed block the leader's block is empty (`empty_past_k`, red without the rule). Rules: one added (BP3, which the owner ordered), none removed. Codex round 1 approved with fixes (a Medium, a Low): BP3's refill once an ancestor commits is tested, and the node README states BP1's `None` cases and floor; the Medium (BP1's wait on a far-future parent) is answered by marshal's cancellation of the proposal, with no new rule, and the owner accepted it as answered (2026-12-13: BV2 bounds certified timestamps to 1 s ahead of honest clocks, and marshal cancels at the leader timeout; no new rule). No round 2. #73, #74 and #75 merged 2026-12-13.
- 2026-12-14: M1 PR 4 built and reviewed: M1 PR 4, the transaction pool and admission (network T2–T5; plan `docs/superpowers/plans/2026-12-13-m1-pr4-pool.md`, approved by the owner on 2026-12-14 with D-1 to D-3, recorded in decision 0039; #77). Two stacked PRs. 4a (`m1/pr4a-pool`): `kestrel_node::pool`'s T4 caches (`Expiring`) and T5 pool (`Pool`). `ledger::order::Priority` is the one tip-per-byte comparison, used by BP2's order and T5's eviction, and `Store::build` takes its pool as an iterator. Rules: none added (T4 and T5 exist), none removed. Codex round 1 approved with fixes (two Mediums, two Lows): the caches expire each entry by its own time, so a clock step back keeps nothing past 10 minutes; `build` reads its pool only after the parent, BV1 and BP3 checks; the arrival counter and `tip_ms + 50` are checked. Round 2 approved with one Medium and two Lows, answered with no code change and no round 3; its Medium (T4's 10 minutes are wall-clock time, the only clock CW gives) is left to the owner. 4b (`m1/pr4b-admission`, stacked on 4a): `kestrel_node::pool::Admission`, T2's checks before any signature check (the spec's T2 text revised as approved), T3's fair queue (4,096; 256 per peer; round robin) under a 2,000-a-second `RateLimiter`, and the recheck when a transaction leaves the queue. The ledger's `authorize` (V4, V5) is the one signature check, `View::account` reads an account at the published tip, and the store answers `committed_recent` by digest from V2's index. Rules: one added (D-1's no-keys drop), none removed (`ledger_error` is deleted for a `From`). Codex round 1 approved with fixes (two Mediums, two Lows): the budget's burst is 2, not 2,000, so no second holds more than 2,002 checks; a transaction the pool still holds counts as verified after its cache entry expires; tests for the per-sender count with one pooled, a retry after a full-queue drop, corrupt records and a certified block's lookup. Round 2 approved with one Medium and two Lows: a dequeue test added, the builder check carried to PR 6, and its Medium (a clock step refills the budget early; CW's clock is wall time) joins 4a round 2's for the owner. No round 3. The owner accepted both wall-clock Mediums as they are (2026-12-14; decision 0039: no monotonic clock).
- 2026-12-13: M1 PR 5 plan approved (#81) with decision 0040: epoch 0's handoff is the genesis (D-1), `Record::open` never creates the record (D-2), K6's record steps tested in `kestrel-signer` until the command lands (D-3). PR 4 merged (#79, #80). 5a (branch `m1/pr5a-record`): the signer record's format, `create` and `open` with strict decoding, K5's retirement from both CW copies, and K6 steps 1–3 with a key drawn from the runtime's generator; 14 unit tests, each stop point a deterministic-runtime restart. Specialist checks: zeroize-audit's Rust source scans found nothing; the constant-time analyzer cannot build a crate file alone, and a manual review found no division, branch, comparison or index on secret bytes. Residual: CW's `Metadata` keeps KEY's value in its map and encode buffers while the record is open.
- 2026-12-13: M1 PR 5a, Codex rounds 1 and 2 (`prompts/reviews/m1-pr5a-codex-findings.md`). Owner decisions (decision 0040): D-4, every signer-record write syncs twice, replacing K5's own second sync, and the residual (a stop between the two syncs, then damage to the newer copy) joins F1, whose upstream fix must also cover `Metadata`'s silent fallback and its version panic; D-5, voting is decided by configuration, K1 step 1 and the empty-record state are deleted, and a voter whose record is missing, lacks a copy, or is empty stops. 21 tests.
- 2026-12-13: M1 PR 5b (branch `m1/pr5b-start`, stacked on 5a): K1's startup decision `Record::start` (steps 1–6 in order; a retirement runs K5 before it returns, and `Reason`'s `Display` is the M2 exit message), K3's `record_vote` (forward only, by a full two-sync write), and `journal_partition`. K0 needs no code (D-1). After 5a's D-5, `start` has no `Observe`, and an empty record is `Missing`. Codex round 1 approved with fixes (`prompts/reviews/m1-pr5b-codex-findings.md`): K3 records votes only for the key K1 authorized; round 2 approved with Lows, applied, with no round 3. 44 `kestrel-signer` tests. PR 6's plan gains requirements 9–12: startup order, K3 off the voting path, the signer sim scenarios, and the record's syncs as S5 T1 flush points.

- 2026-12-14: M1 PR 6 plan approved (#84) with decision 0041 (D-1 to D-6; the owner adds that K3's sender wrapper is transparent, proved by a test, and that macOS caps the descriptor limit at `OPEN_MAX`). 6a (branch `m1/pr6a-store-task`): `node::block::Block`, CW's block traits over a Kestrel block's bytes, and `node::store::StoreTask`, the store's one writer (AP3; requirement 2): each request takes the store's write lock, then runs as a task of the node's context; after Codex round 2's second queue High (rule 3) the owner approved this design in place of a queue and worker. The sim's charge (D-2) uses the store's own execution count. The real-chain fixtures move unchanged from `kestrel-execution`'s tests into `store::testing_chain` (`test-utils`), for the node's and the sim's tests. Signer K3's text and network D2's descriptor check are in the specs.
- 2026-12-14: 6b (branch `m1/pr6b-app`, stacked on 6a): `node::app::App`, which proposes, verifies and delivers through the store writer (AP1–AP5, BV2), and `node::clock::Pause` (AP4). Ten application tests: `verify_verdicts`, `proposal_time_window`, `ancestry_read_only_as_deep_as_needed`, `tip_moves_during_ancestry_fetch`, `clock_jump_abstains`, `propose_is_cancellation_safe`, `leader_proposes_nothing_refused`, `delivery_acknowledges_after_commit`, `delivery_feeds_admission` and `verify_rechecks_before_answering`; execution adds `holds_committed_and_cached` and `build_executes_once`.
- 2026-12-14: 6c (#89, merged): `limits::raise_nofile`, `own_votes` (decision 0043), `start` (decision 0045) and K1 step 6 in the signer (decision 0046). A voter's record is found first, then G4's open, which creates nothing when refused; D2's chain ID from the committed tip's header; K1 for a voter; AP6's inputs (the synced finalization decoded, `start::floor`); K3's record task; R3's retention task (b = tip − 72,000, every 60 s, the `retention_capped` alarm). Codex approved in round 3. Its three deferred tests are 6g's step 1b.
## Up next, in order

1. Spike S1 part 1, simulation suite:
   - **Known miss from PR 5c:** T9's "votes keep flowing". Re-enable the ignored `t9_votes_keep_flowing` when S1 part 2's shard pacing lands, and remove its exclusion from the nightly run (`.github/workflows/nightly.yml`).
   - **Pending from PR 5c:** T11's L3 recovery latency from T3–T6 and T5/T6 restart times (sampled by the harness, no Patch 5 change), and T10's comparison with unpatched CW broadcasts (needs a second vendored build). T7 waits for the node's epoch driver (M1/M3; owner: no simulation-only driver).
2. Spike S1 part 2 (real home PCs): not started; needs the owner's machines, operators and regions (see the consensus spec). It includes pacing block and shard traffic below each validator's measured uplink with Commonware's per-channel quotas, so votes do not queue behind it, measured on a saturated home link (owner, 2026-12-10). Measure peaks, not only averages (owner, 2026-12-10): per-validator upload per second (peak and p99), the leader's burst size per proposal, how long votes queue behind shards, and how long the uplink stays saturated. M6 (batch spreading) stays unless that evidence says otherwise.
3. Spike S3 (handshake), **parked until Commonware releases #6030 and #6031** (check each session: `gh release list -R commonwarexyz/monorepo`). Then the Codex spec review of the handshake spec (`prompts/reviews/handshake-spec-codex.md`), the pin bump (its own PR, owner approval: re-vendor consensus, move the simulation's imports to `simplex::marshal`), then the code PRs. Watch CW #6034 (O-H5) and #6169 (hybrid KEM upstream).
4. Spike S4 (storage and wallet proofs), in five owner-merged PRs: (1) state, merged; (2) history MMR, receipt BMT, the boundary record and G1–G5, with crash tests, merged; (3) proof serving, split in three: (3a) the wallet's proof formats, verifiers and vectors, in review; (3b) the retained-block archive (R3), merged; (3c) store-side proof inputs at the published tip (P4), merged; (3d) the node's ingress and job limits, self-check and panic exit (P1–P3, P5, P6), with an end-to-end `expired` reply followed by a successful request to the same node, in review; (3e) the proof request and reply frames: spec merged (#37), code in review; (4) sync, split in three: (4a) state, Y1 with T9 (c), in review; (4b) history and backfill, Y2–Y3; (4c) young chains, Y4, and the handover, merged (#42), with 4c2's retention bounds (#43, merged) and 4c3's staging marker (in review); (4d) T13, the 7-validator sync from empty storage in `sim/`; (5) the pass-bar measurements, with QMDB's peak memory for a state of about 1M synthetic accounts, so S4 answers whether a node needs 8 or 16 GB (owner, 2026-12-12), merged (#47). Codex prompts for 2–4. Then F5's fix, merged (#48): the store prunes its state log to QMDB's sync boundary on the existing once-per-period schedule. PR 3b was split from the proof inputs (now 3c) to keep each PR to one concern.
5. Spike S5, split around M1 (decision 0028):
   - **Before M1:** the flush-latency checks, and the power-loss checks: a crash at every flush point never double-votes, and a whole-committee power loss and simultaneous restart end in a safe restart or a safe halt. Done in sim on `s5/power-loss-checks` (decision 0032), after six Codex rounds, waiting for the owner's merge; the signer record's and handoff's syncs join T1 in M1.
   - **After M1 runs:** the rest: lying-drive tests, NAT detection, the one-machine-per-key check, Windows host sleep and wake under WSL2, and filesystem rollback, on Linux and on Windows under WSL2.
6. **M1, in ten PRs once its specs are approved (decision 0033):** (1) protocol crate, with item 8 below; (2) ledger and real block execution, with storage G1 writing nothing durable (decision 0034); (3) recent-block index and block building; (4) transaction pool and admission; (5) signer crate; (6) node assembly under the deterministic runtime, with item 7; (7) client channels, with item 6a; (8) state sync; (9) CLI and devnet script, after S3's handshake; (10) characterization, item 9. Consensus T7 (epoch boundary) moves to M3 with the epoch driver.
6a. **M1, node wiring of proof frames:** the proof channel on CW's authenticated p2p. `Ingress::reply_frame`'s `certified` reads the published tip's finalization from marshal (RT3) and, for a terminal tip, its committee record; while marshal holds no finalization for the tip, replies that need it answer `busy` (storage Y6). CW's network message limit is set to at least the largest message of any kind: consensus, block spreading, sync and proof replies (`REPLY_MAX`).
6b. **M1 PR 7 and PR 9, and the wallet (owner, 2026-12-14):** under PR 4's D-1 (decision 0039) a validator admits a transaction only if its sender's keys are stored or supplied. So the load client, and later the wallet, send a new account's payments one at a time until the first send, which stores its keys, is committed. Only then do they send the rest.
6c. **M1 PR 7, wiring admission (PR 4b):** the transaction channel calls `Admission::receive` with the published store, and one verifier task loops `verify_next` under its budget, sleeping when it returns `None`.
6d. **M2/M3, the rotate-key command (decision 0040, D-3):** K6's tests `rotate_key_never_reuses_existing_key`, `rotate_key_crash_before_record_sync` and `rotate_key_after_interrupted_retirement` are `kestrel-signer` unit tests of the record steps until `kestrel validator rotate-key` lands. When it does, they become real CLI tests of the command, and the signer spec's K6 line says so again.
7. **M1, node wiring of catch-up:** `kestrel-node`'s marshal `Update::Block` handler calls `Store::deliver` for each finalized block and acknowledges once it succeeds (execution AP3); `Store::open` takes nothing from consensus (storage spec G4, G5; decision 0034); when peers have pruned the blocks it needs, the node syncs state through Y1–Y4 instead. The node passes its retention rule's b to `prune_retained`, and raises the retention alarm when it reports `Retention::capped` (storage spec R3; owner, 2026-12-12): logged at error level and counted in a metric. A syncing node takes b from `retention` at X. Open (Codex round 2 on PR 4c2): how a syncing node learns b at X before its backfill, since a window over timestamps needs headers below X, and how RT1's wider window (M4) phases in from RT0's while keeping b non-decreasing as the tip grows (storage spec R3). When M3 fixes the epoch length L, derive the history pins' growth per year from it (storage spec R3, F3).
8. **Header reader, receipt leaf and scheme 1:** moved into `kestrel-protocol` by M1 PR 1a, with CI check `protocol_has_no_storage` (protocol P6: no `commonware-runtime`, no `std` feature on `commonware-storage`). `kestrel-wallet` still depends on `kestrel-execution` for the state proof types (`AbsentProof`, `PresentProof`, `Encoding`, `Key`, `Value`, the value bounds) and `history::INACTIVE_PEAKS`, which come with Commonware's QMDB and its runtime.
9. **M1: real end-to-end characterization** (owner, 2026-12-10). The simulation charged no CPU time, so its latencies are network-only. Run real nodes with real crypto, execution, storage and transport, including first-time senders carrying their keys (4,040-byte transactions, protocol spec). Measure CPU per core and memory (peak and steady) per validator next to finality and upload, at n = 7 and 13, against the 4-core / 8 GB / 50 Mbps targets. Include a sync with a handover. Y5 step 8 bounds only the handover's archive and history work; QMDB's memory for the state (its index, activity bitmap, grafted tree and their rebuild scratch, which grow with accounts and retained operations) is measured first in S4 PR 5 at about 1M synthetic accounts (owner, 2026-12-12), and here as part of the whole node.
10. **M2: a note for operators and friends,** in the testnet guide and the setup wizard: testnet balances may be reset at any time. Never restore a validator from a backup, snapshot or clone, and never run one key on two machines: that double-signs. Never add or edit files in the node's data folder (owner, 2026-12-11: a malformed file there is treated as corruption and stops the node). To move or rebuild a validator, use `kestrel validator setup` or `kestrel validator rotate-key` instead (signer spec; owner, 2026-12-11).
11. **M3: checkpoint adoption and trust updates together** (decision 0025): the wallet's C2–C6 and A3–A6, with T4 and T5 and the release-key tooling for trust updates, in one milestone, both gated on C0 and F2.

## Open findings

- **Closed in M1 PR 2d1 (Codex, 2c1 round 3; owner, 2026-12-13):** the genesis High and Medium. The stand-in body hash is deleted. A real block's body is bound by BV1's `tx_root` and `context_digest`, and `Store::create_executed` is behind `test-utils`, which D-3's CI guard covers. Tests: `genesis_redelivered_is_accepted`, and `another_body_under_a_held_header_refused` (another body under the committed genesis or a cached block).
- **F1 (synced signing state repaired as a torn write).** A checksum failure in synced signer-journal data is detected but repaired as a torn write. CW `Metadata` likewise adopts the older copy of the signer record when the newer one fails its checksum: with every record write synced twice (decision 0040, D-4), that matters only after a stop between a write's two syncs followed by damage to the newer copy. The upstream fix must cover both. This is a time-boxed exception to "corruption stops the node": close it with an upstream Commonware fix or our own before M5 (decision 0004, upstream issue draft 1 in `docs/spec/consensus.md`).
- **O1 (cloned or rolled-back signing state can double-sign)** stays open: F1 and accepted gaps AR1–AR5 in `docs/spec/signer.md`.
- **F2 (no evidence for forks across views).** The signer spec's D4 covers conflicts within one view. The wallet's trust window needs any two finalizations of different blocks at one height to be slashable. The M3 staking spec owns it, together with evidence inclusion and historical stake liability. Checkpoints stay disabled until it is approved (wallet-trust spec C0, decision 0016). It must close before M5.
- **F3 (CW persisted MMR keeps obsolete pins): resolved by cadence (owner, 2026-12-11).** Each `prune` of CW's persisted Merkle structure adds the new boundary's pinned-node entries to its metadata and never removes old ones (`merkle/persisted/full.rs` `update_metadata`; still so on CW `main`). Kestrel prunes retention at most once per pruning period: the epoch boundary from M3 (about a day), and 2¹⁸ heights in M2's single epoch. Leftover pins grow by about 480 a year in M2 at the 250 ms target (more if blocks come faster), without patching CW; from M3, the bound is derived from the epoch length L once it is fixed (storage spec R3); blocks are kept up to one period beyond the retention boundary (about 8 days instead of 7 from M4). The upstream issue (`docs/research/cw-persisted-mmr-pins-issue.md`) stays filed, so the cadence limit can be dropped once a CW release trims the entries.
- **F4 (open files at full retention).** CW keeps every section of a segmented journal open, and Linux's usual soft limit is 1,024 files per process (1,048,576 on the development machine). It applies to every node in steady state, not only to the handover.
  - **The archive (owner, 2026-12-12; PR 4c2):** sections grow from 1,024 to 65,536 heights, and retention is capped at `SPAN_MAX` heights (R3). So the archive needs at most 68 sections, 136 files (about 84 at 7 days at 250 ms), down from about 5,200.
  - **History and state log (owner, 2026-12-12; PR 4c3):** 65,536 items per file, up from 4,096. The history holds about two nodes per retained block, so it needs about 140 files under the cap (about 82 at 7 days at 250 ms), down from about 2,200. The state log's sections grow with its retained operations: 40 (80 files) at 10⁶ accounts (2 × 10⁶ records) once pruned, as M-4 observed. Unpruned they grow without bound (F5).
  - **Backup (owner, for M1):** the node raises its soft `RLIMIT_NOFILE` to the hard limit at startup, and refuses to start if that is below what the retention window needs.
- **F5 (the state log was never pruned; found by PR 5): fixed by #48 (merged 2026-12-12).** Each period's prune now prunes the state log to QMDB's sync boundary (Q8). Between prunes it grows by about 911 bytes per balance update, about 47 GB a day at the simulation's loaded rate. A shorter period or a byte threshold would need the owner (decision 0031).
- **F6 (memory under prolonged non-finalization; owner, 2026-12-13).** There is no certification cap: a cap can deadlock for good, since blocks past it are never certified, so no new notarization can finalize the backlog. Nothing then bounds a validator's memory while notarization runs ahead of finalization. **Target:** a validator stays under 16 GB of RAM however long finalization stalls; the fix must bound memory, not raise the ceiling. Resolve before M2 if feasible; required before M5. M1 is not blocked.
  - **Depth.** Sim `m1_rebuild_depth` (n = 7, finalize votes dropped for 3 minutes): at most 1,378 blocks above a member's last finalization.
  - **Store.** The certified path's d layers hold about 12.8 MB a block near the WAL entry's cap (1.65 GB for 129) plus 65 B × d² (1.09 GB for 4,097 empty blocks), and the two terms add up (decision 0037). From 2d1, each cached block also keeps its executed form: 14.9 MB a block near the cap (1.92 GB for 129). This is the heap held after certification, on executed fixtures (`rebuild_memory_full_blocks`); it excludes real blocks' decoding and a branch switch's peak. Before O2, every certification past depth 33 executed d − 33 blocks again.
  - **Consensus.** Simplex keeps every view above the last finalization, less `view_retention`, in memory, with its votes and certificates. The sim's process (seven members and their in-memory storage) went from 325 MiB to 1,893 MiB over the stall.
  - **Liveness risk (inferred, not reproduced).** Before O2, each certification past depth 33 executed d − 33 blocks again: 1.06 s at depth 64 with blocks near the cap, against a 1.5 s certification timeout, after which a node nullifies and never votes to finalize that view. So a deep stall could outlive its cause. O2 removes the repeated rebuild; 2d's stall-and-recover sim run checks recovery.
  - **Plan (owner, 2026-12-13; decision 0037).**
    - O2 now.
    - An honest leader proposes an empty block when its height less its committed height exceeds K (BP3, M1 PR 3c; decision 0038). No format or validity change. K = 256, approved by the owner 2026-12-13 (about 3.8 GB for 256 near-cap fixture blocks on one path from 2d1, estimated; 3.3 GB at O2; within the 16 GB target).
    - Before M5: the enforced rule (O1), specs first.
    - O3 and O4 as upstream issues now (drafts in `docs/research/cw-*-issue.md`, #65); Kestrel patches only if upstream declines. O3 is filed as CW #6228 (2026-12-14); O4 is not filed yet.
    - O5 (CW's marshal keeps a deferred verification alive after Simplex drops it, until finality): bounded by Patch 7, at most 16 certification gates (consensus E1; decision 0044; owner, 2026-12-14). Upstream issue CW #6241 (filed by the owner, 2026-12-14); the offered PR is in `docs/research/cw-dropped-verification-issue.md`.
  - Research and options for the owner: `docs/research/f6-memory-under-non-finalization.md`.
- **F7 (an archive index entry with a wrong size): closed as an accepted residual (owner, 2026-12-14).** Codex (3a round 1) said a Commonware archive read allocates an entry's stored size before checking it. At the pin that is not so for archive values: `Glob::get` reads through `buffer::Write`, whose `read_at` refuses a range past the blob before allocating (`runtime/src/utils/buffer/write.rs:98–107`). CW `main` at 7d15592 is the same; its new `check_range` guards only the owned `Glob::Reader`. What remains is a wrong size that still lies inside the section blob, which can allocate up to the rest of the section (at most 4 GiB, since sizes are `u32`). **Accepted because:** it needs an index entry with a valid checksum and a wrong size (a write bug, or a data directory edited outside the process); it is not reachable from the network; and the node stops either way, because the read fails as corruption or the allocation aborts. No upstream issue and no patch.

- **Store throughput premise (decision 0042; owner, 2026-12-14).** The store writer has no scheduling. Its full work per view (builds, verifications and delivery commits with their syncs) must stay under 50% of the view time under load (0.3 s), at maximum load.
  - **Measured on the development machine** (i5-13600K): 38% with files in RAM, 49% on one consumer QLC SSD. The full-block certification is 111 ms, mostly signature checks; the commit is 35 ms on the drive.
  - **M2:** measure `writer_work_per_block` on the testnet friends' machines. `kestrel validator setup` measures the same work and warns above 150 ms (half the view), refusing above 300 ms (owner approved, 2026-12-14). This restates the owner's earlier 25 ms figure, which predates the measurement (decision 0042, Consequences).
  - **PR 10 or after M1 (owner, 2026-12-14), to cut certify's cost; measure first, no code now:**
    - a verified-signature cache keyed by a transaction's exact bytes, with an entry added only after a successful check (as the legacy kestrel-pos invariant 5);
    - checking a block's transaction signatures in parallel (a pure check, so the result is the same).
  - **M5:** measure again before mainnet.
  - **Proof:** 6e's `m1_stall_recover` counts certifications that miss their view's deadline. Members that stay up get none; the restarted member only from its restart until 10 s after its first certification.

## Reminders

- Owner: file the tracking issue that deny.toml's `paste` ignore needs, and consider adding `vendor-check` and `vendor-upstream-tests` to the `protect main` ruleset's required checks.
- The Windows CI job now builds aws-lc-rs and libcrux (crypto dev-dependencies) for the first time; if it fails there, limit the differential tests to Linux.
- cargo-vet: the Mozilla, Google and Bytecode Alliance audit sets are imported, but they cover few of S2's crates: 19 are fully audited and 124 remain exempted at `spike/s2-address`.
- Consensus spec (S1): equivocation judged by message, not encoding (V10). Implement Patch 4 with Patches 1–3.
- Wallet-trust E3 accepts committees of 1–128 members without the cap; consensus accepts only W1 committees. The wallet's weighted verifier (V5) stays correct either way.
- Protocol spec: every chain's ID is `SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`; validators are identified by their 32-byte account hash.
- Commonware upstream issues filed by the owner (2026-12-14): #6225 (marshal: a block write below the prune floor reports durable; consensus D1, Patch 6), #6226 (persisted Merkle prune keeps obsolete pins; F3), #6227 (replay of conflicting own votes; drop Patch 4 when upstream merges an equivalent check), #6228 (QMDB batches copy their ancestor lists; F6's O3), #6241 (marshal's certification gates bounded only by finalization; F6's O5, Patch 7). Still to file once the owner approves: journal recovery, Windows storage and QMDB proof verification without the runtime (`docs/spec/consensus.md`), and F6's O4 (`docs/research/cw-simplex-unfinalized-view-memory-issue.md`).
- M1 (node crate): test that the runtime keeps `catch_panics = false` and that the process exits on a voter panic, so Patch 4's replay stop really stops the node (Codex, PR #19).
- M1 (CI): a check that a release build of the node binary contains no Commonware mocks and no test-only switch (`test-hedged-vote`; Patch 5's hooks come with `mocks`), for example by building it alone with `--release` and inspecting its resolved features and symbols. Extend it to joint debug builds: once the node depends on Commonware and `kestrel-consensus`, a workspace build with `kestrel-sim` unifies `mocks` and `test-hedged-vote` into the node's dependencies, and a release profile with debug assertions accepts `test-hedged-vote` (owner, after Codex on PR #20). `mocks` unified into a node's debug build would also bring Patch 5's hooks; they are inert outside `kestrel_test::capture` and their logs are capped (spec H1), but the check must still keep them out.
- M4: specify coordinated restart, starting from the inputs listed in decision 0007.
- Before M5: reassess proof of possession for rotated keys (decision 0006) and duplicate-key detection (signer spec AR2, decision 0005).
- Once validator crates use Commonware storage, limit CI's Windows job to crates that build on Windows, such as the wallet (decision 0008).
- When the Windows CI job changes, update the required status checks in the GitHub ruleset in the same pull request.

- Wallet build stages (decision 0018), with validators writing `receipts_root`, `history_root` and `next_committee` from M2:
  - **M2:** certificates, balance and absence proofs, recent receipt proofs, saved proofs and the commit point, the three promises for recent payments, and budgets;
  - **M3:** handoff and catch-up, plus checkpoints once C0 is approved;
  - **M4:** trust updates and revocation;
  - **M4–M5:** old receipt proofs, 7-day retention and the phrase restore.
- M3 staking spec: state and prove the accountability invariant (wallet-trust C0: fork evidence across views, evidence inclusion within 12 h, historical stake liability), and set L, about one day of blocks.
- M3 staking spec, epoch length (owner, 2026-12-11; daily epochs decided, design open question 6): epochs are a fixed block count, but block intervals vary, about 0.3 s when busy and 2 s for idle heartbeats, so a fixed L would make an epoch last about 1 to 8 days. The staking spec must keep an epoch at about one day while staying compatible with Commonware's epocher, which needs each epoch's end height in advance: for example, set epoch e+1's end height at the start of epoch e from certified timestamps. That replaces wallet-trust's fixed `FixedEpocher` L (epoch(h) = ⌊h / L⌋) from M3, so the wallet-trust spec changes with it. Retention pruning follows the epoch boundary from M3 (storage R3).

- 2026-12-13: PR 6's carried requirements (`docs/superpowers/plans/2026-12-13-m1-pr6-node.md`): read ancestry only as deep as the store lacks state, store work on a long-lived task, the sim driving the real node with its stand-ins deleted (sim line count before: 11,617, stand-ins 1,298). Upstream draft for the restarted-validator catch-up lag: `docs/research/cw-restart-catch-up-in-stall-issue.md` (to reproduce on stock CW first).

## Open questions for the owner


- KSTL supply and the staking reward rate (needed by M3).
- The fee floor and the account-creation fee in KSTL.
- Launch committee: 7 validators proposed.
- Whether accounts can require a payment reference.
- Fee payer and multisig: M3 or later?
- Funding for the independent review before the public testnet (M5).
- M3: how the staking spec keeps epochs at about one day when block intervals vary (see Up next, the M3 staking spec's epoch length).
- Steady-state retention and `SPAN_MAX`: header timestamps need only increase, so the protocol does not bound the heights in RT1's 7-day window. The handover's span is capped at 2²² blocks, but R3's steady-state archive keeps whatever span the runtime's b gives, with the same index cost per block. Should the runtime's retention rule (M1/M4) keep b within `SPAN_MAX` as well?

## Production line count

0, reported at the end of each milestone.
