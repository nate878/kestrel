# kestrel-signer

Owns the signing rules on top of Commonware's vote journal: the signer record, provisioning (K7, K8), the startup decision (K1), key retirement and, from M3, key rotation. Coordinated restart is specified in M4.

**Spec:** `docs/spec/signer.md` (approved 2026-12-12); decision 0040.

## Public interface

- `Record<E>`: the signer record, CW `Metadata` partition `PARTITION` (`"signer"`). The node's only reader and writer of it.
  - `Record::provision(context)`: K7. On a partition holding no blob (else `Error::Exists`), draws a key and writes KEY with UNBOUND. Returns `Provisioned`, whose `public_key()` is all that leaves.
  - `Provisioned::bind(self, chain_id)`: K8. Removes UNBOUND and writes BINDING = (`chain_id`, 0, 0). It exists only on `Provisioned`, so a reopened record can never be bound (a `compile_fail` doctest).
  - `Record::open(context)`: opens a voter's record. A missing record, a missing copy, or a record holding neither KEY nor BINDING is `Error::Missing`; a stray blob, UNBOUND without KEY or with BINDING, or any value or key the spec does not allow, is `Error::Corrupt`. A node that does not vote has no record.
  - `retire(chain_id)`: K5. Removes KEY and any UNBOUND and writes the record, so neither of CW's copies keeps it; finishes an interrupted retirement.
  - `new_key(chain_id)`: K6 steps 1–3. Retires any key, then writes a new random key (from the runtime context's generator) with BINDING = (`chain_id`, 0, 0) in one write. Returns its public key.
  - `start(chain_id, epoch)`: K1, steps 0–6 in order. Returns `Startup::Unbound` (step 0: the key is kept, the node stops), `Startup::Vote(key)` or `Startup::Retired(reason)`; a retirement has run K5 before it returns. `Reason`'s `Display` is the exit message. Before returning `Vote`, step 6 writes BINDING = (c, 1, e) when the epoch's journal partition holds a blob and BINDING is older (decision 0046), because CW's replay reports no vote at or below its floor.
  - `record_vote(epoch)`: K3. Writes BINDING = (c, 1, `epoch`) when the key has not voted in `epoch` or later; otherwise writes nothing. Only a voting key records votes.
  - Every write syncs twice, so both copies hold the same record (signer spec, Writes).
- `journal_partition(chain_id, epoch)`: the vote journal's partition, `voter-<chain_id hex>-<epoch>`. The node passes it to Simplex.
  - `binding()`, `has_key()`, `is_unbound()`.
- `Binding`: BINDING's chain ID, `voted` and `last_voted_epoch`.
- BINDING only moves forward: `record_vote` never lowers it.
- `Error`: every variant stops the node.

## Invariants

- A vote is durable in the vote journal before it leaves the process; a retry produces identical bytes (deterministic signing).
- A restored or copied consensus key is retired, never reused: a retired key is absent from both of CW's copies and is never written back.
- `open` never creates a record or a copy, and a voter's record is never empty, so a lost or damaged record never looks like a fresh start.
- After each write both CW copies hold the same record; one damaged copy rolls nothing back. A stop between a write's two syncs followed by damage to the newer copy is open finding F1.
- No code path signs without going through the journal.
- No function takes a secret: keys are drawn inside the record (K7, K6). The secret leaves the record only as the in-process signing key K1 step 6 returns.
- An unbound key (UNBOUND present) never reaches the engine: K1 stops at step 0.
- Every copy of the secret this crate holds is `Zeroizing`. CW's `Metadata` keeps KEY's value in its own map and encode buffers while the record is open.
