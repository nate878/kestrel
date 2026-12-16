# Spec: validator handshake

Status: the identity (I1–I4) and the devnet's interim transport (B1–B3) are in force from M1 PR 9b (decision 0054). The hybrid KEM (P, K, S, D) stays a draft, parked until Commonware's release (P1).
Owner approval: decisions O-H1 to O-H4 taken on 2026-12-10 (decision 0023); spec review pending

## Purpose

Every validator link is encrypted and authenticated by a post-quantum hybrid handshake: X25519 + ML-KEM-768 for key exchange, and the validator's RFC 10073 MLDSA44-Ed25519 composite key as its identity, under role `handshake`. Chain ID, protocol version and the suite are bound into the transcript, so a node from another chain, another version or a classical-only build never completes a handshake. Kestrel adopts Commonware's handshake (SAKE) and record layer (CUPS) as shipped and adds only a KEM and an identity, through Commonware's own traits.

## Scope

**Covers:**
- the Commonware release the handshake needs, and what changes in Commonware (P1–P3);
- the hybrid KEM (K1–K5);
- the transcript and what it binds (S1–S5);
- the identity: `ValidatorKey`'s verifier (consensus spec V8) and the handshake signer (I1–I4);
- admission and bounds on network input (N1–N3);
- no fallback and no downgrade (D1–D3);
- running under WSL2 (W1–W2).

**Does not cover (owned elsewhere):**
- the composite signature, its context and canonical decoding (crypto spec);
- which keys sign which roles, and the consensus key's storage (signer spec);
- peer-set membership, addresses and their rotation across epochs (node spec, M1);
- the public-node ingress channel (node spec, M2);
- the setup wizard's network checks (node spec).

## Definitions

- **CW-main**: Commonware `main` at `e8bfa4c` (2026-12-10). `CW-main path:line` cites that tree. Rules cite it until the pin moves (P1).
- **SAKE**: CW's three-message signed key exchange (`cryptography/src/handshake/sake`), run over a byte stream by `stream::Sake`.
- **CUPS**: CW's encrypted record layer over SAKE's transcript (`stream/src/cups`).
- **Dialer, listener**: the side that opens the TCP connection, and the side that accepts it.
- **chain_id**: the genesis hash (signer spec).
- **ctx(role, chain_id)**: the crypto spec's signature context.

## State and formats

Nothing is persisted. All sizes are in bytes.

### Suite

One suite, fixed at build time, with nothing negotiated:

| Part | Choice | CW type |
| --- | --- | --- |
| Key exchange | X25519MLKEM768 (K1) | Kestrel `HybridKem`, built from CW `X25519` and `MlKem768` |
| Handshake | SAKE `Version::V1` | `stream::Sake` |
| Records | CUPS `Version::V1`, ChaCha20-Poly1305 | `stream::Cups` |
| Identity | composite key, role `handshake` | `ValidatorKey`, Kestrel `HandshakeSigner` |
| Peers | `p2p::authenticated::lookup` | as shipped |

### Hybrid KEM encodings (RFC 10024 X25519MLKEM768 layout, as in CW issue #5905)

```
ek  = ek_mlkem (1,184) ‖ ek_x25519 (32)    1,216
ct  = ct_mlkem (1,088) ‖ ct_x25519 (32)    1,120
ss  = ss_mlkem (32)    ‖ ss_x25519 (32)       64
```

### Network namespace

The `namespace` given to `lookup::Config`:

```
p2p_namespace = ctx(handshake, chain_id)             52 bytes, crypto spec layout
              ‖ "x25519mlkem768/sake-v1/cups-v1/chacha20poly1305"
```

`lookup` passes `union(p2p_namespace, STREAM_SUFFIX)` to SAKE (CW-main `p2p/src/authenticated/lookup/network.rs:217`), and SAKE commits it as the transcript's first packet (CW-main `cryptography/src/handshake/sake/protocol.rs:231-249`).

### Messages on the wire

Each frame is CW's canonical u32 varint length prefix and exactly one fixed-size message (CW-main `stream/src/sake/mod.rs:24-26`).

| Frame | Contents | Size |
| --- | --- | --- |
| Prelude (dialer) | dialer's `ValidatorKey` | 1,344 |
| `Syn` | t_D (8) ‖ ek ‖ sig_D (2,484) | 3,708 |
| `SynAck` | t_L (8) ‖ ct ‖ sig_L (2,484) ‖ confirmation (32) | 3,644 |
| `Ack` | confirmation (32) | 32 |

## Rules

### Commonware release (P)

P1. **Pin.** S3 code builds on the first Commonware release that contains CW PR #6030 (SAKE generic over a `Kem` trait) and #6031 (`commonware-cryptography-ml-kem`). The pin moves in its own pull request, before any S3 code, after owner approval. `vendor/commonware-consensus` is re-vendored from that release with patches 0003–0005 (consensus spec F1); all three apply cleanly to CW-main (checked 2026-12-10).
- Proved by: `scripts/vendor-check.sh`; consensus spec F2; `cargo nextest run -p kestrel-sim`.

P2. **No Commonware patch for the handshake.** Kestrel changes no file in `cryptography`, `stream` or `p2p`. Its handshake code is three implementations of CW traits: `Kem` for `HybridKem` (K1), `Verifier` for `ValidatorKey` (I1) and `Signer` for `HandshakeSigner` (I2).
- Proved by: the vendor list in the consensus spec stays the consensus crate alone; review.

P3. **One verifier per scheme.** ML-KEM-768 is CW's `MlKem768` (aws-lc-sys 0.47.0, already in Kestrel's lock through `aws-lc-rs`); X25519 is CW's `X25519` (`x25519-dalek`). No other ML-KEM or X25519 implementation is linked into a node.
- Proved by: `cargo tree -p kestrel-node -i` check in CI (`ml-kem`, `libcrux-ml-kem` absent from the node's tree).

### Hybrid KEM (K)

K1. **Combination.** `HybridKem` implements CW's `Kem` (CW-main `cryptography/src/lib.rs:600-628`):
- `generate`: `MlKem768::generate`, then `X25519::generate`, both from the caller's generator; ek as laid out above.
- `encapsulate`: ML-KEM-768 to ek_mlkem, then X25519 to ek_x25519. Returns `None` if either returns `None`.
- `decapsulate`: both halves; `None` if either returns `None`.
- ss = ss_mlkem ‖ ss_x25519, held in one CW `Secret<[u8; 64]>`. The two halves are joined by concatenation only. They are never hashed or used alone outside SAKE, which commits all of ek and ct before ss (S2).
- Proved by: unit test `hybrid_kem_round_trip`; vector `vectors/hybrid-kem.json` (fixed generator stream → ek, ct, ss, each half equal to CW's own `MlKem768` and `X25519` outputs for the same draws).

K2. **Exact decoding.** ek decodes only from exactly 1,216 bytes and ct only from exactly 1,120, split at the fixed offsets; each half decodes with CW's own codec.
- Proved by: unit test `hybrid_kem_decode_lengths` (every length from 0 to size + 1).

K3. **X25519 rejection.** A non-contributory X25519 result (an all-zero output, for example from a low-order share) fails the handshake: CW's `X25519` returns `None` (CW-main `cryptography/src/x25519.rs:84-90`), so SAKE returns `InvalidEphemeralKey`.
- Proved by: unit test `hybrid_rejects_low_order_x25519` (every low-order u-coordinate, canonical and non-canonical encodings, as ek_x25519 and as ct_x25519).

K4. **ML-KEM rejection.** An ek_mlkem that fails the FIPS 203 modulus check fails encapsulation. A tampered ct_mlkem decapsulates, by implicit rejection, to an unrelated secret, and the listener's confirmation then fails (`InvalidConfirmation`).
- Proved by: unit tests `hybrid_rejects_mlkem_modulus` and `tampered_mlkem_ct_fails_confirmation`.

K5. **Erasure.** The dialer's decapsulation key is consumed by `decapsulate` and erased on drop, both halves (CW's `MlKem768` and `X25519` keys zeroize). The shared secret lives only in `Secret`, and nothing copies it out.
- Proved by: the S3 zeroize-audit run on `HybridKem`; review.

### Transcript (S)

S1. **SAKE V1 as shipped.** The transcript is CW SAKE V1's (CW-main `cryptography/src/handshake/sake/mod.rs:35-50`): p2p_namespace; then t_D, L, D and ek before sig_D; then t_L and ct before sig_L; then ss. The confirmations are the transcript forked with `confirmation_l2d` and `confirmation_d2l`. CUPS derives its traffic keys from the confirmed transcript.

S2. **What is bound.** Before any secret is used, the transcript has committed the chain ID, the protocol version, the role, the suite label, both identities, both timestamps, both halves of ek and both halves of ct. Each signature covers everything committed before it. Both confirmations cover ss as well.
- Proved by: integration tests `syn_tamper_each_field` and `synack_tamper_each_field` (one flipped byte in each field of `Syn` and `SynAck`, each KEM half separately, fails the handshake); `ack_tamper`; `half_swapped_from_other_session` (ek_x25519 or ek_mlkem replaced with the same half from a second valid `Syn` fails); `identity_substitution` (a valid `Syn` replayed under another claimed key fails).

S3. **Chain and version binding.** p2p_namespace contains ctx(handshake, chain_id), which includes the protocol version. The composite signature's own context is the same ctx (I1). So two nodes that differ in chain ID or protocol version fail at the first signature check.
- Proved by: integration tests `rejects_other_chain` and `rejects_other_version`.

S4. **Both secrets needed.** Every traffic key depends on ss_mlkem and on ss_x25519.
- Proved by: unit test `secret_depends_on_both_halves` (fixing the generator draws and changing one half's secret changes both confirmations).

S5. **Timestamps.** CW's window applies: a peer timestamp must lie in [now − max_handshake_age, now + synchrony_bound) (CW-main `stream/src/sake/mod.rs:33-36`). Kestrel uses the values CW's own `lookup` configuration and examples use: `max_handshake_age` 10 s and `synchrony_bound` 5 s (CW-main `p2p/src/authenticated/lookup/config.rs:219-220`). These clocks are wall-clock time on the network path only; they never enter execution.

### Identity (I)

I1. **`ValidatorKey` verifier** (replaces consensus spec V8's "always false"). `Verifier::verify(namespace, msg, sig)` returns true only if the crypto spec's composite Verify (M3) accepts sig over M = `union_unique(namespace, msg)` under ctx(handshake, chain_id), where chain_id is the process chain (I3). SAKE calls it with an empty namespace and the 32-byte transcript summary (CW-main `cryptography/src/transcript.rs:473-484`). Every other input returns false: unset process chain, non-canonical signature, or a signature under any other role, chain or version.
- Proved by: unit tests `identity_verify_handshake_role`, `identity_rejects_vote_role`, `identity_rejects_other_chain`, `identity_rejects_unset_chain` and `identity_rejects_stripped_half` (an ML-DSA-only and an Ed25519-only signature, each padded to 2,484 bytes, fail).

I2. **Handshake signer.** `HandshakeSigner` implements CW's `Signer` with `PublicKey = ValidatorKey`, signing exactly I1's message. CW's `Random` (used by CW only in tests and examples) draws a key from the given generator; such a signer signs under the process chain, or under the all-zero chain ID while none is set, which no genesis hashes to. No Kestrel path constructs one. It holds the validator's consensus key and signs only under ctx(handshake, chain_id), never under `vote` (signer spec D2, R4). Signing is deterministic (crypto spec M1, decision 0023), as CW's `Signer` contract requires (CW-main `cryptography/src/lib.rs:139-140`), so `Signer::sign` needs no randomness and cannot fail once the signer is built.
- Proved by: unit tests `handshake_signer_only_handshake_role`, `handshake_signer_verifies_under_validator_key` and `handshake_signer_is_deterministic`; crypto spec `consensus_key_signing_is_deterministic`.

I3. **Process chain.** `ValidatorKey` is decoded by CW with no configuration, so the chain ID it verifies under is process-wide. It is set once at node start-up, before the network starts. Setting it again to a different value is an error. Until it is set, I1 returns false, and `HandshakeSigner::new` returns an error. A node process serves one chain.
- Proved by: unit tests `process_chain_set_once` and `identity_rejects_unset_chain`.

I4. **Votes untouched.** Votes and certificates are verified only through Patch 2's scheme (consensus spec V4, V5), never through I1. A handshake signature never verifies as a vote, nor a vote as a handshake signature (crypto spec C2).
- Proved by: unit test `identity_rejects_vote_role`; crypto spec vector `vectors/context-separation.json`.

### Before S3: the devnet's interim transport (B; decision 0054, D-2)

B1. **Classical key exchange, loopback only.** Until S3 lands, the devnet's networks run Commonware's `lookup` with `Cups<Sake<HandshakeSigner>, ChaCha20Poly1305>` at SAKE V1 and CUPS V1, as pinned: X25519 key exchange, with I1–I4's composite identity. Only loopback addresses are configured (network D1). This is the dated exception to the Transport hard rule.
- Proved by: integration test `two_nodes_handshake_over_loopback` (a frame arrives; a key outside the peer set and a node of another chain are refused); network `devnet_config_loopback_only`.

B2. **Its own namespace.** p2p_namespace = ctx(handshake, chain_id) ‖ "x25519/sake-v1/cups-v1/chacha20poly1305", so a B1 node and an S3 node never complete a handshake.
- Proved by: unit test `interim_namespace_differs_from_s3`.

B3. **Keys end with it.** When S3 lands, the devnet is wiped and every devnet key is drawn again. No B1 devnet key outlives the swap.
- Proved by: network D1 (init draws fresh keys and refuses an existing directory), `devnet_init_admits_w1_sizes`.

### Admission and bounds (N)

N1. **Known keys only.** The listener checks the dialer's claimed key and source address against the tracked peer sets (CW `lookup`'s bouncer, CW-main `p2p/src/authenticated/lookup/actors/listener.rs:152`) before reading `Syn`, and verifies sig_D before any KEM work. An unknown key costs one prelude read and no signature check.
- Proved by: integration test `rejects_unknown_key_before_verify` (a counting verifier sees zero calls).

N2. **Bounded input.** Every frame has a fixed maximum size (Messages on the wire) and is decoded exactly. Concurrent handshakes, handshakes per IP and per subnet, and each attempt's deadline are bounded by CW's `lookup` limits. Kestrel sets them as constants in the node crate, not as options. No handshake failure is retried faster than CW's `dial_frequency` and `peer_connection_cooldown`.
- Proved by: CW's stream conformance and fuzz targets; Kestrel fuzz target `handshake_frames` (arbitrary bytes into a listener end to end).

N3. **Failure closes the connection.** Any failure drops the connection and its state, as CW ships it.

### No fallback and no downgrade (D)

D1. **One suite.** The node's network type is fixed at compile time to the suite above. There is no configuration option, feature flag or code path that builds `lookup` with another KEM, SAKE V0, CUPS V0, no handshake or no encryption.
- Proved by: review (one construction site, in `kestrel-node`); the absence of other `lookup::Config` constructions, checked by a grep test in CI.

D2. **Classical peers fail.** A peer running CW's stock X25519 SAKE, SAKE V0 or another suite label cannot complete a handshake with a Kestrel node, in either direction.
- Proved by: integration tests `rejects_classical_dialer`, `rejects_classical_listener`, `rejects_sake_v0` and `rejects_other_suite_label`.

D3. **No plaintext.** No application byte is sent before the dialer's `Ack`, or accepted before the listener verifies it (CW-main `cryptography/src/handshake/sake/mod.rs:27-33`). A connection that sends application frames without completing the handshake is dropped.
- Proved by: integration test `plaintext_peer_dropped`.

### WSL2 (W)

W1. **Works under WSL2.** The handshake and `lookup` are plain TCP on Linux, so a validator under WSL2 (decision 0008) runs the same code. WSL2's mirrored networking mode (`networkingMode=mirrored`, Windows 11 22H2 or later) is a validator requirement (design, Hardware requirements; decision 0023): it keeps the peer's source address. The default NAT mode's `netsh portproxy` rewrites the source address to the Windows host's, which fails `lookup`'s IP check. `bypass_ip_check` stays off. The setup wizard refuses a WSL2 host not in mirrored mode (node spec).
- Proved by: a manual two-machine run on a WSL2 host in S3's pass-bar run, recorded in the pull request.

W2. **Clock.** WSL2's clock can fall behind after the Windows host sleeps. A clock outside S5's window fails every handshake with `InvalidTimestamp`. The setup wizard checks the clock offset at setup, and the node checks it again after the host sleeps and wakes (node spec; design, S5).
- Proved by: unit test `stale_timestamp_rejected`; the WSL2 run in W1 includes a sleep and resume.

## Failure handling

- **Malformed or oversized frame, bad signature, rejected KEM share, failed confirmation, timeout:** the connection is dropped (N3); nothing is stored, so there is nothing to corrupt.
- **Process chain unset:** the network does not start (I3).
- **Resource exhaustion:** bounded by N2; the listener does no KEM work before a valid sig_D (N1).

## Security argument

Assumptions: ML-KEM-768 is IND-CCA2 or X25519's gap Diffie-Hellman problem is hard; the composite is unforgeable if either ML-DSA-44 or Ed25519 is (crypto spec); BLAKE3 behaves as a random oracle for SAKE's transcript; the operating system's generator is sound.

- **Hybrid key exchange.** The transcript commits all of ek and ct before ss (S2), and ss holds both halves (K1). Reading or altering a session needs both halves of ss, so it needs a break of ML-KEM-768 and of X25519. This is the combiner of CW issue #5905 and RFC 10024's layout, with SAKE's transcript as the key derivation, which binds the ciphertexts and public keys as NIST SP 800-227 asks.
- **Authentication.** Both identities are committed before every signature (SAKE V1), so a signature proves its signer's claim. Forging one needs a break of both composite halves. Key confirmation in each direction proves possession of ss.
- **Separation.** ctx binds chain ID, version and role into each signature, and p2p_namespace binds them and the suite into the transcript (S3). A vote signature is never a handshake signature (I4).
- **No downgrade.** There is one suite and nothing to negotiate (D1). A classical or V0 peer fails on frame size or signature (D2).
- **Forward secrecy.** The ephemeral keys and secrets are erased (K5), so a later theft of a consensus key does not open recorded sessions.

## Test plan

| Rules | Tests |
| --- | --- |
| P1 | `vendor-check.sh`, consensus F2, `kestrel-sim` |
| P3 | `cargo tree` check in CI |
| K1–K4 | `hybrid_kem_round_trip`, `vectors/hybrid-kem.json`, `hybrid_kem_decode_lengths`, `hybrid_rejects_low_order_x25519`, `hybrid_rejects_mlkem_modulus`, `tampered_mlkem_ct_fails_confirmation` |
| K5 | zeroize-audit on `HybridKem` |
| S2–S5 | `syn_tamper_each_field`, `synack_tamper_each_field`, `ack_tamper`, `half_swapped_from_other_session`, `identity_substitution`, `rejects_other_chain`, `rejects_other_version`, `secret_depends_on_both_halves`, `stale_timestamp_rejected` |
| I1–I4 | `identity_verify_handshake_role`, `identity_rejects_vote_role`, `identity_rejects_other_chain`, `identity_rejects_unset_chain`, `identity_rejects_stripped_half`, `handshake_signer_only_handshake_role`, `handshake_signer_verifies_under_validator_key`, `process_chain_set_once` |
| N1–N2 | `rejects_unknown_key_before_verify`, fuzz `handshake_frames` |
| D1–D3 | grep test, `rejects_classical_dialer`, `rejects_classical_listener`, `rejects_sake_v0`, `rejects_other_suite_label`, `plaintext_peer_dropped` |
| W1–W2 | manual WSL2 run (mirrored mode, sleep and resume), `stale_timestamp_rejected` |

Integration tests run two nodes over CW's deterministic runtime network where they can, and over loopback TCP for D3 and W1.

## Open questions

Resolved by the owner on 2026-12-10 (decision 0023):
- **O-H1:** deterministic handshake signatures, superseding decision 0021 for `handshake` only (I2).
- **O-H2:** wait for the Commonware release with #6030 and #6031; no `main` pin, no backport (P1).
- **O-H3:** accepted: the hybrid KEM on CW's traits (K1), with an upstream issue asking CW to ship it (CW issue #6169, filed 2026-12-10); the process-wide chain (I3); ML-KEM from CW's aws-lc crate (P3, crypto spec Scope).
- **O-H4:** WSL2 mirrored networking required, the address check kept, and a clock check after sleep and wake (W1, W2).

Still open:
- **O-H5 (watch): upstream API change.** CW PR #6034 (open) replaces `stream::Sake` with `Sake<N>` and per-peer suites. If it ships in the release P1 picks, Kestrel still configures exactly one suite (D1) and the rules stay as written; only the construction site changes.

## Changelog

- 2026-12-10: first draft (S3). Upstream check: CW `main` has SAKE generic over `Kem` (#6030) and ML-KEM (#6031), merged 2026-12-09 and not yet released; no hybrid KEM upstream.
- 2026-12-10: owner decisions O-H1 to O-H4 (decision 0023): deterministic handshake signatures (I2), wait for the release (P1), the KEM, process chain and ML-KEM source accepted, WSL2 mirrored networking required (W1) and a clock check after sleep and wake (W2). Parked until the release.
- 2026-12-15 (M1 PR 9b; owner, decision 0054 D-2): I1–I4 in force, and the devnet's interim transport B1–B3 (classical X25519, loopback only, its own namespace) until S3 lands.
