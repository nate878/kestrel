# 0019: The Windows wallet runs under WSL2 until QMDB proof verification is split out

Date: 2026-12-08
Status: accepted

## Context

The wallet verifies balance proofs with QMDB's verifier, which is compiled only with `commonware-storage`'s `std` feature. That feature pulls in `commonware-runtime`, whose tokio storage backend does not build on Windows (decision 0008). `commonware-consensus` also depends on runtime and storage unconditionally. The design wanted a native Windows wallet if it needed no Commonware storage.

## Decision

- On Windows, the CLI wallet runs under WSL2, as validators do.
- Upstream issue draft 4 (`docs/spec/consensus.md`) asks Commonware to make QMDB proof verification available without `std` and the runtime. When it lands, a native Windows wallet is reconsidered.
- No Kestrel reimplementation of the verifiers.
- Owner decision, 2026-12-08.

## Alternatives considered

- **Reimplement the QMDB verifier:** a second verifier, against "one pinned verifier per scheme".
- **Patch the runtime for Windows now:** a larger upstream change (issue draft 2).

## Consequences

Windows users install WSL2 for the wallet. The CI Windows job keeps building only crates that build natively (decision 0008).
