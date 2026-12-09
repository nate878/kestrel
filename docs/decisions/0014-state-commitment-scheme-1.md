# 0014: State commitment scheme 1 wraps the QMDB root with a version

Date: 2026-12-08
Status: accepted

## Context

The design wants a canonical state root independent of QMDB's disk layout, because QMDB's v2026.11.0 re-encoding changed every root. The wallet needs proofs of presence and absence. QMDB `current::ordered` provides both with a pinned verifier. A different tree would be new authenticated-structure code.

## Decision

Proposed with the wallet-trust spec; it takes effect when the owner approves the spec.

- `state_root = SHA-256("KESTREL-STATE" ‖ scheme u16 ‖ qmdb_root)`, with scheme 1 = QMDB `current::ordered` at `2a4fd93` (MMR family, SHA-256, `ForwardFold`, 32-byte chunks, 24-byte account keys).
- State proofs are a Kestrel envelope (format, scheme, kind, account, `qmdb_root`) around Commonware's codec encoding of the proof, not its disk layout.
- A QMDB change that alters roots becomes scheme 2, activated at a height.
- Only proofs against the current finalized state are served. No historical state proofs.

## Alternatives considered

- **Kestrel's own sparse Merkle tree:** a new mechanism and a second verifier.
- **A bare QMDB root:** a library upgrade could change roots silently.

## Consequences

There is no custom tree code. The wallet's state-proof verifier needs `commonware-storage` with `std`, which does not build on native Windows today (spec open question 2). S4 confirms the parameters and the proof sizes.
