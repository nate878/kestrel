# Upstream issue draft: coded marshal keeps a deferred verification alive after Simplex drops it

For the owner to file on `commonwarexyz/monorepo`. F6's O5. Found by Codex while reviewing M1 PR 6a (round 3). Kestrel's mitigation: one store slot, newest view first (execution AP7; decision 0042).

---

**Title:** consensus/marshal (coding): deferred verifications outlive Simplex's request until finalization, so they accumulate without bound during a finality stall

**Body:**

Version: v2026.11.0 (`2a4fd93`).

**What happens.** `Marshaled::verify` for a coded proposal starts `deferred_verify` and registers its receiver in the certification gates (`marshal/coding/marshaled.rs:1004-1013`). This is deliberate: nullification drops Simplex's verify receiver without cancelling the task, so that `certify` can consume the result later. The gate entry, the task and the block it holds are released when a finalization passes the round (`Gates::retain_after`), when a certification claims the round for another block (`claim`), or when the epoch retires (`marshal/application/gates.rs:159-203`). During a finality stall within one epoch, only the claim applies, and only to rounds that are certified.

During a finality stall, views keep advancing through nullifications or certified notarizations. Each view whose proposal reached `verify` leaves one task and its block (up to the block size bound) alive until finality resumes. The task count grows linearly with the stall's length, and so does any application work those tasks wait on.

For an application whose verification serializes on one resource, such as a state store, the tasks also compete with the current view's verification. In arrival order, the current view waits behind the whole backlog and can miss the certification timeout. That feeds the stall that created the backlog.

**Expected.** A bound on deferred verifications kept alive, independent of finalization. The voter's activity floor (`min_active`) follows finalization, so it does not move during a stall and cannot serve as the bound. Possible fixes:
- Cancel a deferred verification once Simplex has dropped its receiver and more than a configured number of newer ones are held. `certify` already handles a round with no in-progress task by verifying from the block's embedded context (`certify_from_embedded_context`, `marshal/coding/marshaled.rs:516-540`), so a cancelled one could still be certified if Simplex asks.
- Or tell the application when Simplex has dropped a verification, so it can deprioritize the work.

**Workaround we use.** The application's store runs certifications one at a time, newest view first, and skips views at or below the finalized view. This bounds the current view's latency, but not the memory of the tasks CW keeps.
