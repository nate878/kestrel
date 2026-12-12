# Codex review: S5 part 1, power loss and flush latency before M1 (diff mode)

**Mode:** diff. Review `git diff s4/state-prune...HEAD` on branch `s5/power-loss-checks`. It is stacked on F5 (`s4/state-prune`), which is stacked on PR 5.

**Spec:**
- `docs/spec/signer.md`: A1, A2, the test plan's shared harness, T1 and T4, and the new section "S5 part 1, before M1" (P1–P3).
- `docs/decisions/0028-s5-split-around-m1.md` and `0032-s5-part-1-power-loss-in-sim.md`.
- `docs/spec/consensus.md`: H5 (crash points) and T6.

Commonware is pinned at v2026.11.0. The deterministic runtime's crash is `commonware-runtime` `deterministic.rs` `start_and_recover` / `Runner::from(checkpoint)`. The torn-write model is `storage/faulty.rs`, where the retention policy is fixed when each write is issued. `storage/memory/mod.rs` keeps unsynced writes local until a sync.

**What changed:**
- `sim/src/scenarios/s5_power_loss.rs`:
  - P1 halts one member at each flush point (H5's journal sync points, and the block store's), then crashes the whole runtime. Unsynced writes are lost, prefix-torn or subset-torn. A second run restarts every member from that storage, keeping the vote ledger across both runs, and runs the harness checks.
  - P2 is the same, at a random moment, with a restart together or one by one.
- `sim/src/node.rs` and `sim/src/harness.rs`: a journal write-buffer setting, 1 MiB by default and 64 bytes in S5.
- `sim/src/measure/flush.rs`: A2's check through CW's storage (ignored test).

**Please check:**
1. Does P1 test what T1 asks for at each existing flush point: before, during (torn) and after? Specifically:
   - Is the whole-committee crash a sound model of the power losses the spec names?
   - Does the 64-byte buffer make the "during (torn)" case real?
   - Do the assertions on the victim's journal prove the tear happened, without depending on a seed by chance?
2. Is the pass bar checked across the loss? Look at:
   - the ledger carried into the second run, and `observe_relay` replacing the parent source;
   - D4 conflicts between a vote released before the loss and one released after it;
   - M3 and B3.
   Could the second run pass vacuously, for example with nothing released after the restart, or with finality never passing the old tip?
3. Is anything stated as proved, in the spec section, decision 0032, the README or STATUS, that the code does not prove? In particular:
   - the claim about a single node's power loss;
   - the claim about the time to the first vote;
   - P3's labels.
4. Does anything here weaken an existing scenario? Look at the changed default plumbing for `write_buffer`, and the twins spec.

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
