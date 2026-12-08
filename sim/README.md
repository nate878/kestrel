# kestrel-sim

Owns the single deterministic simulation suite, built on Commonware's deterministic runtime.

**Spec:** Each scenario cites the spec rule it checks.

## Public interface

None yet.

## Invariants

- Every run is reproducible from its seed.
- Long runs happen in the nightly workflow, not by hand.
