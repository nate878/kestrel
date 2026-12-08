# 0001: Adopt the Kestrel 3 testnet plan

Date: 2026-12-08
Status: accepted

## Context

Kestrel 1 and 2 grew sloppy and needed redesigns mid-build. Kestrel 3 is a fresh start: a post-quantum payments chain for a small community, built by one developer. The design in `docs/design/kestrel-3-testnet-plan.md` was reviewed by Codex twice, Gemini once and ChatGPT twice. The final verdict was GO for specs and spikes.

## Decision

Build Kestrel 3 as specified in the design document. The main choices:

- **Consensus:** Commonware Simplex (v2026.11.0, `2a4fd93`) with three patches: stake weighting, post-quantum vote certificates assembled locally, and a post-quantum handshake. Batch spreading is a later milestone (M6).
- **Signatures:** the RFC 10073 ML-DSA-44 + Ed25519 composite. Recovery keys use SLH-DSA-SHA2-128s. Validator links use X25519 + ML-KEM-768. Hashing is SHA-256. Every scheme carries a label, so it can be swapped by upgrade.
- **Validators:** 4–20 on home PCs (7 proposed at launch). The launch limit is about 300 payments/s, with blocks final in ~0.25 s and payments in ~0.4 s.
- **Wallet:** a self-verifying CLI wallet, on by default, with a `--trust-node` opt-out.
- **Restarts:** ordinary restarts trust Commonware's vote journal. Restored or copied keys are retired. Unrecoverable signer loss is handled by a coordinated restart through a state export with a fresh chain ID.
- **Testnet:** about a year. Mainnet cryptography (Falcon, aggregation, 32-byte addresses) is decided at a crypto checkpoint.

## Alternatives considered

- **Kudzu, Minimmit, Alpenglow and short-MAC transactions:** rejected, because they need n ≥ 5f+1.
- **Falcon at launch:** rejected, because FIPS 206 is not final.
- **Return of the MAC:** rejected. It has no public proof of authorization, and validators holding the shared keys could forge payments.
- **Batch spreading at launch:** deferred. It is not needed at friend-scale traffic.
- **Same-chain disaster recovery:** deferred until a formal spec exists.

## Consequences

The launch throughput is modest and grows by upgrades. Two specs (signer, wallet trust) and five spikes come before production code. Any change to consensus, signing, formats or economics needs a spec update and owner approval.
