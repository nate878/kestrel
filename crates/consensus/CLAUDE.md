# kestrel-consensus: read before touching anything here

This crate holds every Kestrel patch to Commonware Simplex. Spec: `docs/spec/consensus.md`. Commonware is pinned at v2026.11.0 (`2a4fd93`).

## The patches (nothing else may change upstream behaviour)

1. **Stake weighting.** The quorum is Q = ⌊2W/3⌋ + 1 over the epoch's frozen integer weights. It applies to notarize, nullify, finalize, certificate assembly, every verification path and the skip gate. Seats may be counted only for rotation, bitmaps and resource limits.
2. **Post-quantum vote scheme.** An attributable `certificate::Scheme` built on the composite signature from `kestrel-crypto`.
3. **Local certificates.** Routine certificate broadcasts are suppressed. The nullify retry keeps its certificate, and certified tips are exchanged when a validator joins or reconnects.

## Invariants

- **Finalizing.** Finalize only a complete block that has been reconstructed, executed, validated and stored durably. Notarize follows Commonware's coded checks.
- **Fault tolerance.** Never accept a protocol or shortcut that needs n ≥ 5f+1.
- **Patch list.** Every diff against upstream is listed in the spec, with the reason and the tests that cover it.

## Pitfalls

- **Count-based code paths:** grep upstream for `quorum`, `participants().len()` and `Faults::` before assuming weights are used.
- **Testing:** changes here run the `sim/` suite and the twins tests, not just unit tests.
- **Batch spreading** is milestone M6. Do not start it without its own approved spec.
