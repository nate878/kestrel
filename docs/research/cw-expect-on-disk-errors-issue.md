# Upstream issue draft (low priority): disk errors at startup panic in marshal and the Simplex voter

Not filed. Low priority (owner, 2026-12-14; decision 0047): Kestrel accepts these panics as "the node stops", because neither CW runtime catches task panics by default, so the process exits (`runtimes_do_not_catch_task_panics`, `engine_task_panic_stops_the_runtime`). Found by Codex in M1 PR 6d, rounds 1 and 2.

---

**Title:** consensus: storage errors during marshal and voter startup panic instead of returning an error

**Body:**

Version: v2026.11.0 (`2a4fd93`).

Several startup paths `expect` on storage results that a damaged or unavailable disk can produce:
- `marshal/core/actor.rs:336` and `:339`: `ensure_genesis_anchor` stores and syncs the genesis anchor with `expect("failed to store startup anchor")` and `expect("failed to sync startup anchor")`;
- `simplex/actors/voter/actor.rs:1121`: the voter opens its journal with `expect("unable to open journal")`;
- `simplex/actors/voter/actor.rs:1151`: replay uses `expect("unable to replay journal")`.

With `catch_panics` off, the runtime's default, the panic ends `Runner::start` and the process exits, so the node stops. With `catch_panics` on, the actor's task ends while the rest of the node keeps running. The application learns of it only by watching the actors' handles.

Would you accept a change in which `Actor::init` and the voter's start return a `Result`, or surface the storage error through the actor's handle, so that applications can report a typed startup failure? We would be glad to help with a PR. Nothing here is a correctness bug for applications that keep `catch_panics` off.
