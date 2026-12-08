# 0009: The composite signature rule covers online signatures; offline keys are standalone SLH-DSA

Date: 2026-12-08
Status: accepted

## Context

The hard rule in `CLAUDE.md` said every signature is the RFC 10073 MLDSA44-Ed25519 composite. But the design always made validator authority keys, account recovery keys and the owner's release and checkpoint keys standalone SLH-DSA-SHA2-128s (design, Cryptography). Codex flagged the contradiction.

## Decision

- **Composite rule.** The hard rule covers consensus, transaction and network-identity signatures. These are the RFC 10073 composite, with chain ID, version and role in the context, and both halves must verify.
- **Offline keys.** Validator authority, account recovery, release and checkpoint keys are standalone SLH-DSA-SHA2-128s, each under its own role in the context.
- **Approval.** The owner approved this hard-rule change.

## Alternatives considered

- **Composite for offline keys too:** rejected; the offline keys exist to survive a break of lattice and elliptic-curve schemes, and hash-based signatures alone give that.
- **Leave the rule as written:** rejected; it contradicts the design and the signer spec.

## Consequences

The rule now matches the design. Every SLH-DSA role is listed in a spec's context table (the signer spec for authority and release-genesis roles; the wallet-trust spec for checkpoints and releases).
