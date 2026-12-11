# 0023: Handshake: Commonware's SAKE with a hybrid KEM, deterministic handshake signatures, WSL2 mirrored networking

Date: 2026-12-10
Status: accepted by the owner on 2026-12-10 (handshake spec O-H1 to O-H4); takes effect when the spec pull request merges

## Context

Writing the handshake spec for spike S3 (`docs/spec/handshake.md`) raised four choices:
- **Upstream progress.** Upstream Commonware merged SAKE generic over a `Kem` trait (#6030) and an ML-KEM crate backed by aws-lc (#6031) on 2026-12-09. Neither is in a release, and upstream has no hybrid KEM: issue #5905 describes one, and combinator PR #5859 was closed.
- **Deterministic signing.** The same day, Commonware's `Signer` contract gained "signing must be deterministic" (CW `8e977c3`). `Signer::sign` cannot return an error. Decision 0021 had made handshake signatures hedged, on the premise that Commonware does not constrain them.
- **Chain ID at verify time.** `ValidatorKey` is decoded by Commonware with no configuration, so its verifier cannot be told the chain ID per call.
- **WSL2 networking.** Under WSL2's default NAT networking, `netsh portproxy` replaces a peer's source address with the Windows host's. Commonware `lookup`'s address check on known validators then fails.

## Decision

- **Adopt upstream; wait for the release.** S3 code waits for the first Commonware release containing #6030 and #6031. There is no pin to a `main` commit and no local backport. The handshake needs no Commonware patch.
- **Hybrid KEM on Commonware's traits.** Kestrel implements Commonware's `Kem` for X25519MLKEM768: RFC 10024's layout and #5905's concatenated secrets, with SAKE V1's transcript as the key derivation. An upstream issue asks Commonware to ship it, so Kestrel can drop its own (CW issue #6169).
- **ML-KEM from Commonware.** ML-KEM-768 is Commonware's aws-lc-backed `MlKem768`, not the RustCrypto `ml-kem` crate the design named. A node links one implementation.
- **Deterministic handshake signatures.** This supersedes decision 0021 for the `handshake` role only. `tx` and `payment-request` stay hedged. The consensus key now signs both of its roles deterministically.
- **Process-wide chain ID.** The chain ID is set once per process, before the network starts. A second set with a different value is an error. Until it is set, `ValidatorKey`'s verifier rejects everything.
- **WSL2 mirrored networking is required** (Windows 11 22H2 or later) and becomes a validator requirement. `lookup`'s address check stays on. The setup wizard checks the clock, including after the host sleeps and wakes.

## Alternatives considered

- **Pin a `main` commit:** this breaks the crates.io vendoring of consensus spec F1 and needs a git source in `deny.toml`.
- **Backport #6030:** a local patch across `cryptography`, `stream` and `p2p` (upstream touches about 40 files), against "upstream over local patches".
- **Keep handshake signatures hedged:** this breaks Commonware's documented `Signer` contract and has no way to report a generator failure except aborting. It also gains little, because the same key signs every vote deterministically.
- **Chain ID inside `ValidatorKey`:** impossible, because Commonware decodes the key with no configuration. A fixed all-zero chain ID in the handshake context would break the hard rule that every network-identity signature binds the chain ID.
- **WSL2 NAT mode with `bypass_ip_check`:** this weakens the address check for every peer of that node.

## Consequences

S3 is parked until Commonware's release. The pin bump is then its own pull request: re-vendoring consensus with patches 0003–0005 (they apply cleanly to `main` at `e8bfa4c`) and moving the simulation's imports to upstream's new `simplex::marshal` path. Kestrel carries about 100 lines of KEM code until upstream ships the combiner. Windows 10 hosts cannot run validators. `CompositeSigningKey::sign` now hedges only the account roles. Revisit the signing mode if Commonware drops the determinism requirement, and the KEM once upstream ships one.
