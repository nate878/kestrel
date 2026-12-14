# 0040: the signer record in M1 (M1 PR 5)

Date: 2026-12-13
Status: accepted (owner, 2026-12-13, with the M1 PR 5 plan, #81)

## Context
M1 PR 5 builds the signer record, K0, K1, K3, K5 and K6's record steps (decision 0033). Three points needed a decision before code:
- what K0's handoff record is while M1 runs one epoch;
- what `open` does with a record that is not there, since CW's `Metadata::init` creates both blobs when they are absent;
- where K6's record tests live before its command exists.

## Decision
- **D-1: in M1, epoch 0's handoff record is the genesis.** The node's epoch is 0, and its committee is the one the genesis body names. That body's hash is the chain ID the store was created with and checks at every open (network D2). There is no separate epoch-0 record. M3 brings the handoff record with the epoch driver, and K0's two sim tests run from then.
- **D-2: `Record::open` never creates the record.** A `signer` partition with no blob is `Missing`, and the node stops (network D2). Only provisioning calls `Record::create`, which refuses a partition that already holds a blob.
- **D-3: K6's record steps are proved by `kestrel-signer` unit tests**, under the spec's names `rotate_key_never_reuses_existing_key`, `rotate_key_crash_before_record_sync` and `rotate_key_after_interrupted_retirement`. They become CLI tests when `kestrel validator rotate-key` lands (M2/M3; STATUS). `setup_never_reuses_existing_key` stays with the wizard.

## Alternatives considered
- An epoch-0 handoff record written at provisioning, as network D2 said: a storage format with no reader until M3, duplicating what genesis and the store already make durable.
- Letting a lost record open empty (K1 step 1, run without voting): safe, but it is the silent fresh start network D2 forbids.
- Waiting for the CLI to test K6: leaves the retirement and new-key steps untested until M3.

## Consequences
K0 needs no code in M1. One rule is added (the record's open rule, signer spec), and none removed; it cannot be dropped, because without it CW's `init` silently writes an empty record. K0's sim tests and T10 wait for M3's epoch driver.
