# 0040: the signer record in M1 (M1 PR 5)

Date: 2026-12-13
Status: accepted (owner, 2026-12-13: D-1 to D-3 with the M1 PR 5 plan, #81; D-4 after Codex round 1 on #82; D-5 after round 2)

## Context
M1 PR 5 builds the signer record, K0, K1, K3, K5 and K6's record steps (decision 0033). Three points needed a decision before code:
- what K0's handoff record is while M1 runs one epoch;
- what `open` does with a record that is not there, since CW's `Metadata::init` creates both blobs when they are absent;
- where K6's record tests live before its command exists.

## Decision
- **D-1: in M1, epoch 0's handoff record is the genesis.** The node's epoch is 0, and its committee is the one the genesis body names. That body's hash is the chain ID the store was created with and checks at every open (network D2). There is no separate epoch-0 record. M3 brings the handoff record with the epoch driver, and K0's two sim tests run from then.
- **D-2: `Record::open` never creates the record.** A `signer` partition with no blob is `Missing`, and the node stops (network D2). Only provisioning calls `Record::create`, which refuses a partition that already holds a blob.
- **D-3: K6's record steps are proved by `kestrel-signer` unit tests**, under the spec's names `rotate_key_never_reuses_existing_key`, `rotate_key_crash_before_record_sync` and `rotate_key_after_interrupted_retirement`. They become CLI tests when `kestrel validator rotate-key` lands (M2/M3; STATUS). `setup_never_reuses_existing_key` stays with the wizard.

- **D-4: every signer-record write syncs twice (K3, K5, K6 step 3).** Both `Metadata` copies then hold the same record, so one damaged copy rolls nothing back. This general rule replaces K5's own second sync. CW `Metadata` adopts the older copy when the newer one fails its checksum (CW `storage/src/metadata/storage.rs:99-125`, `232-242`), and it cannot tell that from a crash during a sync. So the case that remains is a stop between a write's two syncs followed by damage to the newer copy. It brings back the record before that write: a retired key (one that `rotate-key` retired, since K1's own triggers are durable and retire it again), or an older BINDING. It is part of open finding F1, whose upstream fix must also cover `Metadata`'s silent fallback (Codex round 1 on #82, High).

- **D-5: voting is decided by configuration; K1 step 1 is deleted.** A node that does not vote never has a signer record. A voter whose record is missing, lacks one of `Metadata`'s two copies, or holds neither KEY nor BINDING stops (`Missing`). `Metadata` opens a zero-length or absent copy as valid and empty, and resets one that fails its checksum (CW `storage/src/metadata/storage.rs:164-183`, `232-242`). So a lost copy beside a damaged one would otherwise open as an empty record, which K1 step 1 ran without voting (Codex round 2 on #82, High, the same spot as round 1's). This removes K1 step 1, the record's empty state and `Startup::Observe`, and with them round 1's zero-length check. Open still never creates a copy, and a stray blob is corruption.

## Alternatives considered
- An epoch-0 handoff record written at provisioning, as network D2 said: a storage format with no reader until M3, duplicating what genesis and the store already make durable.
- Letting a lost record open empty (the old K1 step 1, run without voting): safe, but it is the silent fresh start network D2 forbids.
- For D-5, keeping K1 step 1 and recording a lost copy beside a damaged one under F1: safe, but silent.
- Waiting for the CLI to test K6: leaves the retirement and new-key steps untested until M3.
- For D-4, patching CW `Metadata` to stop on a damaged copy: it cannot tell damage from its own interrupted write, so it would also stop nodes after ordinary crashes, and it would vendor a second CW crate.
- For D-4, a new accepted gap (AR6) with no code change: it leaves a single damaged copy able to roll the record back at any time.

## Consequences
K0 needs no code in M1. Two rules are added (the record's Open and Writes rules), and two are removed (K5's own second sync, now the Writes rule, and K1 step 1 with the empty-record state). Open cannot be dropped, because without it CW's `init` silently writes an empty record. K0's sim tests and T10 wait for M3's epoch driver.
