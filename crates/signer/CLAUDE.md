# kestrel-signer: read before touching anything here

This crate decides when a validator may sign. A bug here can double-sign and get stake slashed. Spec: `docs/spec/signer.md`.

## Invariants

- **Durability.** Every vote decision and its exact signed bytes are durable in Commonware's vote journal before the signature leaves the process. A retry produces identical bytes: votes are signed deterministically (decision 0003).
- **Exclusions across views.** Never nullify and finalize the same view. Never sign a pair of votes that the signer spec's D4 conflict table lists for one view.
- **Restart.** The validator resumes from the journal's floor and never signs at or below it.
- **Restored or copied keys.** A missing, older or other-chain journal (the signer record's BINDING check) or a restore through the wizard retires the consensus key permanently. Damage Commonware detects stops the node. Same-epoch rollback of the whole data directory and single-section journal damage (open finding F1) are known gaps. The only way back is a new key registered through the offline authority key, effective at the next epoch.
- **Authority keys.** Standalone SLH-DSA. They sign key rotations and coordinated-restart reports only, each under its own signature context.
- **No back doors.** No code path signs without going through the journal. Test-only shortcuts are compiled out of release builds.

## Pitfalls

- **Windows flushes.** A Windows flush is not a Linux `fsync`. Use the storage primitives the spec names and test on both operating systems.
- **The one-instance check is a warning, not the safety guarantee.** Safety comes from retiring keys.
- **Every bug fix starts with a failing test.** Crash-injection tests live in `sim/`.
