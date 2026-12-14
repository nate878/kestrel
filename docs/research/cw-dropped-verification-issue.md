# Upstream issue draft: coded marshal keeps a deferred verification alive after Simplex drops it

For the owner to file on `commonwarexyz/monorepo`. F6's O5. Found by Codex while reviewing M1 PR 6a (round 3). Kestrel's mitigation: one store slot, newest view first (execution AP7; decision 0042).

---

**Title:** consensus/marshal (coding): deferred verifications outlive Simplex's request until finalization, so they accumulate without bound during a finality stall

**Body:**

Version: v2026.11.0 (`2a4fd93`).

**What happens.** `Marshaled::verify` for a coded proposal starts `deferred_verify` and registers its receiver in the certification gates (`marshal/coding/marshaled.rs:1004-1013`). This is deliberate: nullification drops Simplex's verify receiver without cancelling the task, so that `certify` can consume the result later. The gate entry, the task and the block it holds are released only by `Gates::retain_after(finalized_round)` (`marshal/application/gates.rs:194-203`).

During a finality stall, views keep advancing through nullifications or certified notarizations. Each view whose proposal reached `verify` leaves one task and its block (up to the block size bound) alive until finality resumes. The task count grows linearly with the stall's length, and so does any application work those tasks wait on.

For an application whose verification serializes on one resource, such as a state store, the tasks also compete with the current view's verification. In arrival order, the current view waits behind the whole backlog and can miss the certification timeout. That feeds the stall that created the backlog.

**Expected.** A bound on deferred verifications that no longer matter, independent of finalization. For example:
- cancel a deferred verification once its view is below the voter's activity floor (`min_active`), which Simplex will never certify;
- or let the application learn when Simplex has dropped a verification, so it can deprioritize the work.

**Workaround we use.** The application hands its store to verifications one at a time, newest view first, and skips views at or below the finalized view. This bounds latency, but not the memory of the tasks CW keeps.
