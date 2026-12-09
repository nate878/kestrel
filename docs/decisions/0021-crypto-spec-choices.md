# 0021: Deterministic signing for every role, ID preimage and the ZIP-215 difference

Date: 2026-12-09
Status: accepted

## Context

Writing the crypto spec for spike S2 left three choices that earlier records do not settle:
- Decision 0003 makes votes deterministic, but says nothing about the other composite roles or about SLH-DSA.
- The hard rule says IDs hash the message, but not what exactly is hashed.
- Kestrel verifies Ed25519 under ZIP-215 (`ed25519-consensus`, design), which is cofactored. The S2 references, aws-lc-rs and libcrux, are cofactorless. With canonical encodings enforced, the two still differ on signatures that carry a small-order component.

## Decision

- **Deterministic everywhere.** Every composite role signs with the FIPS 204 deterministic variant (rnd = {0}^32). SLH-DSA signs with the FIPS 205 deterministic variant (opt_rand = PK.seed). The crate needs no random-number source for signing, and every signature is reproducible from published vectors.
- **ID preimage.** `ID = SHA-256("KESTREL-ID" ‖ ctx(role, chain_id) ‖ M)`. Hashing the same context the signature binds makes an ID specific to the role, chain and version. Signature bytes are never an input.
- **ZIP-215 stays.** Kestrel accepts signatures that differ from cofactorless verifiers only by a small-order component. These signatures need the signer's secret key, every node runs the same verifier, and the ML-DSA half must also verify. They are published as vectors and are not counted as differential disagreements.

## Alternatives considered

- **Hedged ML-DSA for transactions:** deferred to the owner (crypto spec, open question 1). It would need a randomness source in the crate, and transactions gain nothing from determinism beyond reproducible vectors.
- **ID over the message alone:** rejected; the same bytes signed for two roles or two chains would share an ID.
- **Reject a torsion component in R:** deferred to the owner (crypto spec, open question 2). It removes the difference, at the cost of about one extra scalar multiplication per verification.
- **Cofactorless Ed25519 (`ed25519-dalek` `verify_strict`):** rejected for now; the design pins ZIP-215, whose batch and single verification agree.

## Consequences

Signing is reproducible, and votes keep the byte-identical retries that Commonware needs. The FIPS 204 §3.4 side-channel caveat now covers wallets as well as validators (signer spec AR5). If the owner chooses hedged signing for transactions, a later record supersedes the first point. The differential pass bar excludes only the N5 class, and that class is tested by its own vectors.
