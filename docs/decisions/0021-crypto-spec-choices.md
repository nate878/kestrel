# 0021: Signing randomness, ID preimage, the ZIP-215 differences, Ed25519 signing and addresses

Date: 2026-12-09
Status: accepted

## Context

Writing the crypto spec for spike S2 left choices that earlier records do not settle. The owner decided them after Codex's first review of the spec and the code (`prompts/reviews/crypto-spec-codex-findings.md`, `prompts/reviews/crypto-s2-code-codex-findings.md`):
- Decision 0003 makes votes deterministic, but says nothing about the other composite roles or about SLH-DSA.
- The hard rule says IDs hash the message, but not what exactly is hashed.
- Kestrel verifies Ed25519 under ZIP-215 (`ed25519-consensus`, design), which is cofactored. The S2 references, aws-lc-rs and libcrux, are cofactorless. They differ on small-order keys, mixed-order keys and R points with a torsion component.
- `ed25519-consensus` 2.1.0 wipes the seed and scalar of its signing key but not the nonce prefix of the expanded key.
- The design's 24-byte addresses were sized for the testnet; decision 0001 left 32-byte addresses to mainnet.

## Decision

- **Hedged signing except for votes.** `vote` signs with the FIPS 204 deterministic variant (rnd = {0}^32), because Commonware compares encoded votes and requires deterministic schemes. Every other composite role (`tx`, `payment-request`, `handshake`) uses the FIPS 204 default hedged variant, with rnd from the operating system's generator. The owner decided this for transactions; Claude applied the same reading to payment requests and handshakes, which Commonware does not constrain. Published vectors are made through a test-only deterministic entry point. SLH-DSA keeps the FIPS 205 deterministic variant (opt_rand = PK.seed): its keys are offline and sign rarely.
- **ID preimage.** `ID = SHA-256("KESTREL-ID" ‖ ctx(role, chain_id) ‖ M)`. Hashing the same context the signature binds makes an ID specific to the role, chain and version. For a vote, M is Commonware's per-kind namespaced message (crypto spec C4), so the three kinds have distinct IDs. Signature bytes are never an input, so hedged signatures do not change IDs.
- **ZIP-215 stays, with every difference classified.** Kestrel rejects small-order keys and accepts mixed-order keys and R points with a torsion component. No extra check on R or A is added. Only a key holder can produce the accepted classes, and every node runs the same verifier. Each class is pinned by vectors with every reference's exact verdict (crypto spec N5). The differential tests allow no difference at all.
- **Ed25519 signs with `ed25519-dalek`.** Its `zeroize` feature wipes the signing key and the expanded key of each signature on drop. `ed25519-consensus` remains the only verifier. Both produce RFC 8032 signatures, which are deterministic, so the published vectors are unchanged, and a test checks that both crates give identical bytes. A simpler proven option was not found: `ed25519-consensus` has no zeroizing signer, and `ed25519-zebra` would replace the verifier as well.
- **Addresses use 32-byte hashes.** An address is `k1`, a type character and the Bech32m encoding of `SHA-256("KESTREL-ADDR" ‖ type ‖ suite ‖ composite public key ‖ recovery fingerprint)`, with Bech32m from the `bech32` crate.
- **No stack scrubbing.** Compiler-made copies of secrets are an accepted risk (crypto spec Z1).

## Alternatives considered

- **Deterministic everywhere:** the S2 draft's choice. It needs no randomness source, but it gives up the fault and side-channel protection of FIPS 204's default for wallet signatures, which gain nothing from determinism.
- **ID over the message alone:** rejected; the same bytes signed for two roles or two chains would share an ID.
- **Reject torsion in R:** rejected by the owner. It alone would not match cofactorless verifiers, since mixed-order keys remain; rejecting both costs a scalar multiplication per key and per signature.
- **Cofactorless Ed25519 (`ed25519-dalek` `verify_strict`):** rejected; the design pins ZIP-215, whose batch and single verification agree.
- **Patch `ed25519-consensus` upstream to wipe the prefix:** possible later, but it leaves S2 waiting on an external release.
- **24-byte addresses:** 48 characters instead of 61, at about 2^96 rather than 2^128 quantum work.

## Consequences

The composite crate now needs the operating system's generator for non-vote signatures; signing fails if it is unavailable. Votes keep the byte-identical retries that Commonware needs, and the FIPS 204 §3.4 side-channel caveat applies to validators' votes only (signer spec AR5). Two Ed25519 crates are in the tree: one signs, one verifies. The signer and wallet-trust layouts that carry an account hash grow from 24 to 32 bytes.
