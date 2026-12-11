# 0024: Storage: QMDB's absence-proof invariant checks, variable-size QMDB, two wallet-trust corrections

Date: 2026-12-10
Status: accepted by the owner on 2026-12-10 (storage spec O-S1 to O-S3; O-S1 corrected the same day after Codex round 1); takes effect when the spec pull request merges

## Context

Writing the storage spec for spike S4 (`docs/spec/storage.md`), and checking it against the pinned Commonware (`2a4fd93`), raised three questions:
- **The absence-proof panics.** Commonware's `exclusion_proof` panics, through `unreachable!` and `assert_eq!`, when an empty database's last log operation is not a `Commit` with its own floor. The first draft treated this as reachable on corrupt disk state through a wallet's request. The owner checked against `2a4fd93` and current `main`, and Codex agreed:
  - init rewinds the log to its last `Commit`;
  - merkleizing a batch that empties the database always sets the commit's floor to its own location.

  So both branches are invariant checks, reached only through a Commonware writer bug or tampering that passes the checksums, never through disk corruption or network input.
- **Two value sizes.** The execution spec stores an account's keys apart from its balance leaf. That needs two value sizes under the single root that state scheme 1 defines.
- **Wallet-trust errors.** The wallet-trust spec named `Bagging::ForwardFold` for QMDB, but QMDB fixes its root bagging to `BackwardFold`. Its provisional receipt still used 24-byte account fields, after decision 0021 moved account hashes to 32 bytes.

## Decision

- **Accept the invariant checks as shipped.** No local patch to `commonware-storage` and no upstream issue. A panic in the proof-serving task must stop the node: the runtime runs with `catch_panics` off, and a test checks that such a panic exits the process (storage spec Q7, P6).
- **Use Commonware's variable-size QMDB.** Scheme 1 uses `qmdb::current::ordered::variable`, so balance leaves and key records share one root and balance proofs stay small.
- **Correct wallet-trust:**
  - scheme 1 uses QMDB's own root bagging, `BackwardFold`;
  - the receipt's `sender` and `recipient` are 32 bytes, so a receipt is 132 bytes.

## Alternatives considered

- **Patch `commonware-storage` to return an error, or file an upstream issue asking for one:** neither is needed for a branch that only a writer bug reaches. The first would also be the first patch outside the consensus crate.
- **Fixed-size QMDB, padding the balance leaf to the key record's size:** larger balance proofs.
- **Two QMDB instances:** two roots, which changes scheme 1.
- **Keep `ForwardFold`:** impossible, because QMDB does not let the bagging be set.

## Consequences

A Commonware writer bug that broke the invariant would stop the node through a panic, not an orderly error. Disk corruption is handled by checksums and the storage spec's restart checks (G4), not by these branches. The execution spec must define both record shapes within the 4,096-byte value bound. Every S4 vector is re-run when the pin moves (storage spec V2).
