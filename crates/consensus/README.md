# kestrel-consensus

Owns Kestrel's patches to Commonware Simplex: stake weighting, the post-quantum vote scheme and local certificates.

**Spec:** `docs/spec/consensus.md`.

Built on `commonware-consensus` 2026.11.0, carried in `vendor/commonware-consensus/` with Kestrel's patch files (spec F1–F3; see `vendor/README.md`). It is Linux-only, because Commonware's runtime does not build on Windows (decision 0008); Windows validators use WSL2.

## Public interface

None yet.

## Invariants

- The quorum is more than two-thirds of the epoch's frozen stake, with n ≥ 3f+1. No protocol that needs n ≥ 5f+1.
- Only a complete block that has been executed, validated and stored durably is finalized.
- Every diff against upstream Commonware is listed in the spec with its reason and tests.
