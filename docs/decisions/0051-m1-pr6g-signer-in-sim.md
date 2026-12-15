# 0051: the signer in the simulation (M1 PR 6g)

Date: 2026-12-14
Status: accepted (owner, 2026-12-14): D-1, D-3 and the `kestrel-signer` dev-dependency approved; the PR 9 blocker is recorded as open, with the owner's preferred direction (Consequences)

## Context
6g puts the signer record in the sim's coded runs (plan Task 9): the signer scenarios, the record's syncs as S5 flush points (P1), and three tests deferred from 6c. Four points needed a choice:
- where the record's crash points live;
- how a sim member's record holds the member's committee key, when K6 draws a new random key and genesis must name the key first;
- how to fail a retention prune, which writes storage only past `PRUNE_PERIOD` (2^18) committed heights;
- what "stays stopped" means when a voter panic ends the whole deterministic run.

## Decision
- **D-1: the record's crash points are in the sim's storage namespace, not in `kestrel-signer`.**
  - Each record write is two CW `Metadata` syncs (decision 0040, D-4). Each sync reaches storage as one durable operation on one of the two copies: a write with `WriteOptions::SYNC`, or a `sync` after an unsynced write and resize (CW `storage/src/metadata/storage.rs`, `write_next_version`).
  - `Ns` already sees every operation on a member's partitions (decision 0048; the marshal `Hold`). Its new `Crash` halts the member before or after the n-th durable operation on partition `signer`, and keeps the copy's writes in flight, so P1 builds a tear from the exact bytes.
  - This replaces the plan's "crash points under a test feature in `record.rs`, as Patch 5's". No signer code changes, there is no test hook in the record, and the halt is at the storage operation itself.
- **D-2: provisioning writes the member's committee key through K6's own write.**
  - The sim's `Validators` make each member's key from a seed, and genesis names it.
  - `node::provision_record` queues that seed in the member's `Member::draw`, and `Ns`'s generator returns queued bytes before the runtime's. Then `Record::create` and `new_key(chain_id)` run unchanged, and provisioning asserts that the record holds that key.
  - Every coded member now starts as a voter (`votes: true`), and the engine gets K1's key.
- **D-3: the prune case is proved by a failed store request.**
  - A prune is a store request. A failed request fires the store's stop signal, and `retain` then ends (`store.rs`, `ask`).
  - `store_failure_stops_the_node` fails a delivery under injected storage faults, and checks that `Running::stopped()` resolves `Fatal`. A real prune failure would need 2^18 committed heights in a unit test.
  - **The same path (checked):** `Worker::serve` propagates the store's error with `?` from `Request::Deliver` (`store.deliver`) and from `Request::Prune` (`store.prune_retained`) alike. `StoreTask::ask`'s `Err(e)` arm then sends `Fatal` on the stop signal, so neither request has an error path of its own.
- **D-4: a damaged journal "stays stopped" because the damage survives a failed replay.**
  - A voter panic ends the deterministic run, as it ends the node's process (decision 0047), and the run's checkpoint is not recoverable after a panic.
  - `damaged_journal_stays_stopped` therefore replays the damaged journal through CW twice before the restart, and each replay fails at the same item. CW repairs only torn tails, never a complete item that fails to decode (`journal/segmented/variable.rs`, Repair). The restart then panics in the voter.

## Alternatives considered
- **Crash points in `record.rs` under a test feature** (the plan): a new hook in safety code, with its own feature and thread-local state, which halts before or after `Metadata::sync` and cannot see the write in flight.
- **A test-only `Record` method that writes a given key:** a second way to put a key in the record, which the signer crate's invariant "no test-only shortcuts" argues against.
- **Building the sim's committee from keys the records draw:** genesis needs the keys before the chain ID exists, and K6 needs the chain ID. It is the same circularity as D-2, inverted.
- **A prune hook in the store:** a new mechanism, only for a test of a path the store already shares.

## Consequences
- Rules: none added or removed. P1 gains the record's flush points (signer spec), and K1, K2 and network D2 name their sim proofs.
- The sim adds `kestrel-signer` as a dev-dependency.
- Every coded run now writes BINDING at its members' first votes. The PR suite passes unchanged.
- **Open, blocks PR 9 (`kestrel devnet init`):** K6 writes KEY with BINDING = (c, 0, 0) in one write, and c is the hash of a genesis that names the keys. So init cannot call `new_key` before genesis exists, and genesis cannot exist before the keys. The sim avoids this with D-2's queued draw, which is sim-only.
  - **The owner's preferred direction** (2026-12-14). It is to be specified in PR 9's plan, and is not built now:
    - provisioning generates the key inside the signer record as "unbound" and exports only the public key;
    - once genesis exists, one later write binds the chain ID;
    - the signer refuses to sign while the key is unbound;
    - the private key never leaves the record.
  - The same flow serves the devnet and, at M5, real validators. There is no "import a given key" API.
  - It changes the signer record's states and K1, so it needs a signer spec change with the owner's approval in PR 9.
