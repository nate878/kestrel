# kestrel-signer: read before touching anything here

This crate decides when a validator may sign. A bug here can double-sign and get stake slashed. Spec: `docs/spec/signer.md`.

## Invariants

- **Durability.** Every vote decision and its exact signed bytes are durable in Commonware's vote journal before the signature leaves the process. A retry re-sends the stored bytes; it never re-signs.
- **Exclusions across views.** Never nullify and finalize the same view. Never sign two different votes for one slot.
- **Restart.** The validator resumes from the journal's floor and never signs at or below it.
- **Restored or copied keys.** Any sign of a restored disk, a copied key or a damaged journal retires the consensus key permanently. The only way back is a new key registered through the offline authority key, effective at the next epoch.
- **Authority keys.** They sign key rotations only, under their own signature context.
- **No back doors.** No code path signs without going through the journal. Test-only shortcuts are compiled out of release builds.

## Pitfalls

- **Windows flushes.** A Windows flush is not a Linux `fsync`. Use the storage primitives the spec names and test on both operating systems.
- **The one-instance check is a warning, not the safety guarantee.** Safety comes from retiring keys.
- **Every bug fix starts with a failing test.** Crash-injection tests live in `sim/`.
