# kestrel-consensus

Owns Kestrel's patches to Commonware Simplex: stake weighting, the post-quantum vote scheme, local certificates and the replay corruption check (Patch 4: the node stops on two conflicting own votes in its journal). Patch 5 is test-only: compiled only into Commonware's own tests and into debug builds with Commonware's `mocks` feature, which only `kestrel-sim` enables, it gives the simulation an L3-off switch, an ordered trace of stalls, counted replies and view transitions, a count of open stalled asks, and crash points. Every hook is inert outside `kestrel_test::capture`, and every log has a fixed maximum size.

**Spec:** `docs/spec/consensus.md`.

Built on `commonware-consensus` 2026.11.0, carried in `vendor/commonware-consensus/` with Kestrel's patch files (spec F1–F3; see `vendor/README.md`). It is Linux-only, because Commonware's runtime does not build on Windows (decision 0008); Windows validators use WSL2.

## Public interface

Patches 1 and 2 (spec W, V) are new code here and change no upstream file.

- `committee`: `Member` (key and weight), `Committee` (a record passing wallet-trust E3), `AdmittedCommittee::admit` (W1: n = 3f + 1, 4 ≤ n ≤ 127, 3 × top-f < W), `quorum` (W2: ⌊2W/3⌋ + 1 in u128) and `CommitteeError`, whose `kind()` names the failed check.
- `key`: `ValidatorKey` (the 1,344-byte composite public key as Commonware's `PublicKey`; canonical decoding; its `Verifier::verify` is handshake I1, V8) and `VoteSignature` (2,484 bytes).
- `handshake` (handshake spec I1–I3, B2; decision 0054): `set_process_chain(chain)` sets the process chain once (all zeros refused); `HandshakeSigner::new(key)` is CW's `Signer` over the consensus key, signing `union_unique(namespace, msg)` under ctx(handshake, chain), deterministically; `interim_namespace(chain)` is B2's p2p namespace.
- `certificate`: `Certificate` (signer bitmap ‖ k ‖ k signatures) and `max_certificate_size`, a `const fn` (V7). Decoding reads `bit_count`, the bitmap and k into fixed-size scratch and checks bit_count ≤ n, trailing bits, k ≤ n, k = popcount ≥ 1 and that all k signatures are present before it allocates anything. n is at most 128 (E3), including the codec's "unbounded" config for trusted storage.
- `scheme`: `CommitteeVerifier` (Commonware `certificate::Verifier`, built from any `Committee`; the weighted check V5 that validators and wallets share) and `Scheme` (`certificate::Scheme`, built from an `AdmittedCommittee` and a `ValidatorConsensus` key; deterministic signing V2, attestation checks V4, assembly V6). `CommitteeVerifier::vote_id(subject)` is the vote ID (V11): I1's `message_id` over C4's M under ctx(vote, chain_id), independent of signature bytes. `NAMESPACE` is `KESTREL_SIMPLEX`.
- `finalization`: `PROPOSAL_MAX` (130), `FINALIZATION_MAX` (315,627: the largest proposal and a certificate for 127 members), `CodedCommitment` (CW's coded commitment over SHA-256, as finalizations and block contexts carry it) and `finalized_block(bytes)`, the block a finalization's coded commitment names. It returns `None` unless CW's own `Finalization` decoder accepts the bytes whole, the commitment's coding config and Patch 2's certificate included. It does not verify signatures. The store's WAL and the wallet use these (execution spec, WAL entry). `verify_finalization(bytes, &CommitteeVerifier) -> Option<Finalized { epoch, block }>` refuses bytes over CW's `Finalization::max_encode_size` for that committee's size before decoding (wallet-trust B1), decodes with that size, and verifies the certificate (V5); the wallet's E2 uses it.
- `context`: `canonical_context::<D>(bytes)` decodes a block's context bytes as a Simplex `Context<D, ValidatorKey>`, where D is the parent's coding commitment, with Commonware's codec, and refuses them unless the result re-encodes to exactly those bytes (`ContextError`; protocol P1). Vector `vectors/block-context.json`. `context::check(bytes, epoch, parent, schedule)` is BV1's context items (execution spec): a canonical context whose round is in the block's epoch, whose leader is the schedule's for that round, and whose parent commitment names the header's parent; it returns the leader (`ContextReject`).
- `genesis`: `GENESIS_CODING` (one data shard, one extra), `genesis_context::<B>(first_member)` (round (0, 0), the first member as leader, parent view 0 with three zero digests) and `genesis_commitment::<B>(genesis_digest, first_member)` (the digest twice, that context's hash, the same coding): what every node derives for genesis, which carries no context bytes (protocol spec, Block). The first member is the lowest key, since W1 admits only ascending keys. The sim builds its genesis with them.
- `leader`: `pinned()` is O-C6's elector, CW's `RoundRobin<Sha256>` with no seed; `Schedule::new(committee)` orders the members as the consensus scheme does, and `leader(round)` is the member it elects, so block validity and consensus name the same leader.
- Test fixture, feature `test-hedged-vote` only: `Scheme::sign_hedged_for_test(subject, rng)`, a second valid vote signature with other bytes (spec V10). Enabled only by `kestrel-sim`; a release build with it fails to compile (kestrel-crypto).

Published vectors are in `vectors/` (W1, W2, V2, V5). They are checked on every test run and regenerated only with a spec change (`cargo test -p kestrel-consensus -- --ignored regenerate_vectors`).

## Invariants

- The quorum is more than two-thirds of the epoch's frozen stake, with n ≥ 3f+1. No protocol that needs n ≥ 5f+1.
- Only a complete block that has been executed, validated and stored durably is finalized.
- Every diff against upstream Commonware is listed in the spec with its reason and tests.
- Certificate acceptance sums signer weights against Q; it never counts seats (W4). `CommitteeVerifier` is the only verification path; `Scheme` delegates to it (V1).
- A `Scheme` exists only for an admitted committee, so under it seat counts and weights decide alike (W3).
- A vote signs C4's M under ctx(`vote`, chain_id), deterministically; a non-member never signs (V2).
