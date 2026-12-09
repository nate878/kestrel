# 0005: Key retirement signals use one signer-record field

Date: 2026-12-08
Status: accepted

## Context

The design retires a consensus key on a damaged or missing journal, a journal older than the node's last known state, the same key voting elsewhere, or a restore detected by the wizard. Commonware opens an absent journal partition as an empty journal (`storage/src/journal/segmented/manager.rs:280-300`). Each epoch also starts a new partition (`consensus/src/simplex/config.rs:208-212`). So a lost journal looks the same as a fresh one.

## Decision

- **The record.** The consensus key lives in a Commonware `Metadata` store (`signer`) together with one BINDING value: chain ID, whether the key has voted yet, and the last epoch in which it voted.
- **When it is written.**
  - with the key, in one sync, as "no vote yet";
  - after the first durable own vote of each epoch, which the reporter sees only after the journal sync;
  - atomically, as "no vote yet" on the new chain, when a node adopts a verified restart genesis naming its old chain.
- **Durable epochs.** An epoch's engine starts only after its handoff record is durable.
- **Journal names.** They carry the full chain ID.
- **Start checks.** Before each epoch's engine starts, a chain mismatch, an older journal, or a missing journal for the last voted epoch retires the key.
- **Damage Commonware detects** stops the node on every start.
- **The wizard never reuses a key.**
- **Own key voting elsewhere** is detected only from on-chain evidence in M3.
- **No machine-ID binding.**
- **Retiring** removes the key from both `Metadata` copies. Retiring always leaves BINDING without KEY, which marks the retirement. An interrupted retirement is completed on the next start or by `rotate-key`.

## Alternatives considered

- **Record the epoch when the engine starts:** rejected; a crash before anything is journaled would retire the key falsely.
- **Machine-ID binding:** rejected; disk-image and VM restores copy machine IDs, and it adds state.
- **Local detection of our own key's votes in certificates:** rejected; new machinery for a partial signal.

## Consequences

One small value, written once per epoch, with nothing for operators to configure. Not detected (signer spec):
- a copy of the key voting elsewhere before M3 (AR2);
- a rollback of the record and journal together in any epoch, or of the journal alone to a non-empty prefix within the current epoch (AR3). The hard rule "a restored key is retired" is enforced by the wizard, which always makes a new key, not by detection. Detection would need a durable record outside the data directory, which was rejected as new machinery;
- journal loss between the first vote and the BINDING write (AR4).

Reassess duplicate-key detection before M5.
