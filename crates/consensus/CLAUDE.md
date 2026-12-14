# kestrel-consensus: read before touching anything here

This crate holds every Kestrel patch to Commonware Simplex. Spec: `docs/spec/consensus.md`. Commonware is pinned at v2026.11.0 (`2a4fd93`).

## The patches (nothing else may change upstream behaviour)

1. **Stake weighting.** The quorum is Q = ⌊2W/3⌋ + 1 over the epoch's frozen integer weights, and every certificate acceptance weighs signers against it. Committees must be n = 3f + 1, with the f heaviest holding under one-third of W (spec W1). Admission is only for building the consensus `Scheme`. The `CommitteeVerifier` that validators and wallets share needs no admission (V1). Under that shape seat counts and weights decide alike (W3, with proof), so Commonware's count-based batcher, skip gate and coding threshold stay unpatched (W5). Never accept a committee that breaks W1.
2. **Post-quantum vote scheme.** An attributable `certificate::Scheme` built on the composite signature from `kestrel-crypto`.
3. **Local certificates.** Routine certificate broadcasts are suppressed. The nullify retry keeps its entry certificate. Every timeout that builds a nullify, the first included, sends the resolver a `Stalled` request for the current view (spec L3), so a node left behind can re-enter. At most one stalled ask is open per node.
4. **Replay stop.** Replay stops on two different own votes of one kind for one view (spec R1–R3).
5. **Test-only simulation hooks.** The simulation's L3-off switch, ordered trace, open stalled-ask count and crash points, compiled only into Commonware's tests and debug builds with `mocks`; inert outside `kestrel_test::capture`, and every log capped (spec H1–H5).

The fork is vendored at `vendor/commonware-consensus/`, with one patch file per patch (spec F1–F3).

## Invariants

- **Finalizing.** Finalize only a complete block that has been reconstructed, executed, validated and stored durably. Notarize follows Commonware's coded checks.
- **Fault tolerance.** Never accept a protocol or shortcut that needs n ≥ 5f+1.
- **Patch list.** Every diff against upstream is listed in the spec, with the reason and the tests that cover it.

## Pitfalls

- **Count-based code paths:** grep upstream for `quorum`, `participants().len()` and `Faults::` before assuming weights are used.
- **Testing:** changes here run the `sim/` suite and the twins tests, not just unit tests.
- **Batch spreading** is milestone M6. Do not start it without its own approved spec.
