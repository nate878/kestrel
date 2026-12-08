# 0005: Key retirement signals use one signer-record field

Date: 2026-12-08
Status: accepted

## Context

The design retires a consensus key on a damaged or missing journal, a journal older than the node's last known state, the same key voting elsewhere, or a restore detected by the wizard. Commonware opens an absent journal partition as an empty journal (`storage/src/journal/segmented/manager.rs:280-300`). Each epoch also starts a new partition (`consensus/src/simplex/config.rs:208-212`). So a lost journal looks the same as a fresh one.

## Decision

- **The record.** The consensus key lives in a Commonware `Metadata` store (`signer`) together with one BINDING value: chain ID and last epoch in which this key voted.
- **When it is written.** BINDING is written after the first durable own vote of each epoch, which the reporter sees only after the journal sync.
- **Start checks.** Before each epoch's engine starts, a chain mismatch, an older journal, or a missing journal for the last voted epoch retires the key.
- **Damage Commonware detects** stops the node on every start.
- **The wizard never reuses a key.**
- **Own key voting elsewhere** is detected only from on-chain evidence in M3.
- **No machine-ID binding.**
- **Retiring** removes the key from both `Metadata` copies.

## Alternatives considered

- **Record the epoch when the engine starts:** rejected; a crash before anything is journaled would retire the key falsely.
- **Machine-ID binding:** rejected; disk-image and VM restores copy machine IDs, and it adds state.
- **Local detection of our own key's votes in certificates:** rejected; new machinery for a partial signal.

## Consequences

One small value, written once per epoch, with nothing for operators to configure. Not detected: a whole data directory restored within the same epoch and started without the wizard (AR4), and a copy of the key voting elsewhere before M3 (AR3).
