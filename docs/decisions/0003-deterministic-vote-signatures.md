# 0003: Deterministic vote signatures; evidence by message

Date: 2026-12-08
Status: accepted

## Context

Commonware signs a nullify again on every retry, including after a restart (`actors/voter/state.rs:545-566`). It requires deterministic signatures because it compares encoded votes to detect equivocation (`consensus/src/simplex/config.rs:158-160`). With hedged ML-DSA, a retry would be a different encoding of the same vote. Separately, `ed25519-consensus` (ZIP-215) accepts some non-canonical encodings, and RFC 10073 §9.2.2 says the composite is not SUF-CMA.

## Decision

- **Deterministic signing.** Votes use the FIPS 204 deterministic ML-DSA variant (rnd = {0}^32, FIPS 204 §3.4 and Algorithm 2 line 5); Ed25519 is already deterministic. RFC 10073 allows this: §3.2 step 4 calls `ML-DSA.Sign(mldsaSK, M', mldsa_ctx=Label)` without fixing rnd, and §10.2 adds no requirement on the components.
- **Retries.** A retry produces identical bytes.
- **Evidence.** Equivocation is defined by one conflict table (signer spec D4), shared with the consensus spec: two votes by one key in the same chain, epoch and view whose (kind, decoded subject) pair is listed. Two encodings of one subject are never evidence.
- **Canonical encodings.** Verifiers reject any non-canonical encoding of either signature half or of a public key.
  - Ed25519 points are checked by decompressing and re-compressing them, because a library byte type round-trips its input unchanged.
  - S must be < L.
  - ML-DSA values must decode under FIPS 204 and re-encode to the input.
- **Carry-over.** These rules go to the crypto and consensus specs.

## Alternatives considered

- **Hedged ML-DSA with stored retry bytes:** rejected; it needs a Commonware voter patch so that retries re-send journal bytes instead of re-signing.
- **Hedged ML-DSA with equivocation judged by message only:** rejected; the journal entry and the retry would still differ, and Commonware's comparison would need patching.

## Consequences

Retries and restarts are byte-identical, and Commonware runs unpatched. FIPS 204 §3.4 caveat: the deterministic variant "should not be used on platforms where side-channel attacks are a concern and where they cannot be otherwise mitigated", particularly fault attacks. We accept this for home validators, where fault injection needs physical access to the signer's machine. Revisit if remote fault attacks (for example Rowhammer against ML-DSA signing) become practical, or if Commonware stops re-signing retries.
