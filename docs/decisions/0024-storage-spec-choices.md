# 0024: Storage: accept QMDB's absence-proof panic, variable-size QMDB, two wallet-trust corrections

Date: 2026-12-10
Status: accepted by the owner on 2026-12-10 (storage spec O-S1 to O-S3); takes effect when the spec pull request merges

## Context

Writing the storage spec for spike S4 (`docs/spec/storage.md`), and checking it against the pinned Commonware (`2a4fd93`), raised three questions:
- **The absence-proof panic.** Commonware's `exclusion_proof` panics, through `unreachable!` and `assert_eq!`, when the last log operation is not a `Commit` with its own floor. That only happens when stored state is already inconsistent. A wallet's request can reach it, and Kestrel's code rules forbid panics on network-reachable paths.
- **Two value sizes.** The execution spec stores an account's keys apart from its balance leaf. That needs two value sizes under the single root that state scheme 1 defines.
- **Wallet-trust errors.** The wallet-trust spec named `Bagging::ForwardFold` for QMDB, but QMDB fixes its root bagging to `BackwardFold`. Its provisional receipt still used 24-byte account fields, after decision 0021 moved account hashes to 32 bytes.

## Decision

- **Accept the panic.** It is reached only on already-corrupt state, where stopping the node is the required result. Kestrel adds no local patch to `commonware-storage`. An upstream issue asking for an error instead of a panic is drafted in the storage spec, and the owner files it.
- **Use Commonware's variable-size QMDB.** Scheme 1 uses `qmdb::current::ordered::variable`, so balance leaves and key records share one root and balance proofs stay small.
- **Correct wallet-trust:**
  - scheme 1 uses QMDB's own root bagging, `BackwardFold`;
  - the receipt's `sender` and `recipient` are 32 bytes, so a receipt is 132 bytes.

## Alternatives considered

- **Patch `commonware-storage` to return an error:** it would be the first patch outside the consensus crate, for a path reached only after corruption.
- **Fixed-size QMDB, padding the balance leaf to the key record's size:** larger balance proofs.
- **Two QMDB instances:** two roots, which changes scheme 1.
- **Keep `ForwardFold`:** impossible, because QMDB does not let the bagging be set.

## Consequences

On already-inconsistent state, a wallet's absence-proof request stops the node through a panic rather than an orderly error. The outcome is the same as "corruption stops the node", but there is no orderly shutdown path. Revisit when upstream returns an error. The execution spec must define both record shapes within the 4,096-byte value bound. Every S4 vector is re-run when the pin moves (storage spec V2).
