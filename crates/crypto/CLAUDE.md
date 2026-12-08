# kestrel-crypto: read before touching anything here

Spec: `docs/spec/crypto.md`. Everything here implements published standards exactly. This crate contains no new math.

## Invariants

- **Composite signatures.** Kestrel uses RFC 10073 MLDSA44-Ed25519-SHA512 exactly:
  - fixed prefix, suite label, context length, context, then the SHA-512 prehash;
  - both halves sign the same bytes;
  - the label is also passed to ML-DSA;
  - both halves must verify.
- **Context.** Chain ID, protocol version and role (`tx`, `vote`, `proposal`, `handshake`, `authority`, `checkpoint`, `release`), encoded unambiguously.
- **One pinned verifier per scheme.**
  - ML-DSA: RustCrypto `ml-dsa` ≥ 0.1.2.
  - Ed25519: ZIP-215 via `ed25519-consensus`.
  - Every acceptance rule has a published test vector.
- **Key registration.** Weak and small-order Ed25519 keys are rejected.
- **IDs** hash canonical messages, never signature bytes.
- **Addresses** are `k1`, a type character, then Bech32m of the first 24 bytes of SHA-256 over the address tag, type, suite, both public keys and the recovery-key fingerprint.
- **Key derivation.** A BIP-39 phrase (256-bit entropy), then PBKDF2-HMAC-SHA512, then hardened, versioned HKDF-SHA256 paths keyed by network, index, suite and purpose.
- **Secrets** are zeroized on drop and never logged or formatted.

## Pitfalls

- **aws-lc-rs** is for differential tests only. Its verify API takes no context string.
- **Changing an encoding** breaks consensus. Any change needs a spec update, new vectors and owner approval.
- **Run Trail of Bits `constant-time-analysis` and `zeroize-audit`** on changes here.
