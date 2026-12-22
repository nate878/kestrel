# Spec: consensus

Status: draft (spike S1, part 1)
Owner approval: approved 2026-12-12 (PR #50)

## Purpose

Kestrel finalizes blocks with Commonware Simplex. A block is final once validators holding more than two-thirds of the epoch's frozen stake sign it, and no two different blocks are ever finalized at one height while less than one-third of that stake is Byzantine. This spec fixes the four Kestrel patches that make Simplex weigh stake, sign with post-quantum votes, build certificates locally, and stop on a corrupted own-vote journal. It says exactly what changes upstream and what stays as shipped, and why the parts left as shipped are still correct.

## Scope

**Covers:**
- the Commonware pin and how the patched crate is carried (F1–F3);
- the committee rules consensus needs, and the quorum (Patch 1, W1–W6);
- the post-quantum vote and certificate scheme, including the weighted verification wallets rely on (Patch 2, V1–V11);
- local certificate assembly and the stalled-view fetch (Patch 3, L1–L5);
- stopping on conflicting own votes at replay (Patch 4, R1–R3);
- the simulation's test-only hooks (Patch 5, H1–H5);
- a skipped block write in marshal reports failure (Patch 6, D1);
- marshal keeps at most 16 certification gates (Patch 7, E1);
- the transport drops a frame over its channel's limit before queueing it (Patch 8, N1);
- how a block travels from proposal to finalization under weights (B1–B4);
- the Quint model (M1–M5) and the deterministic simulation suite for S1 part 1 (T1–T17);
- requirements carried from the signer spec, and upstream issue drafts.

**Does not cover (owned elsewhere):**
- how the committee is chosen, effective weights, the cap's rounding and ties, and slashing (staking spec, M3);
- the committee record and finalization bytes as served to wallets (wallet-trust spec);
- the composite signature, its context and canonical decoding (crypto spec);
- the vote journal, signer record, key retirement and the D4 conflict table (signer spec);
- block contents, execution and state (protocol and execution specs);
- the validator transport handshake (S3);
- batch spreading (milestone M6, its own spec);
- S1 part 2, the runs on real home PCs (listed at the end, not started).

## Definitions

- **CW**: Commonware at release v2026.11.0, commit `2a4fd93`. `CW path:line` cites that tree.
- **Committee**: an epoch's members, in strictly ascending order of public-key bytes (the order of CW's `ordered::Set`), each with an integer weight. n is the member count.
- **W**: the sum of the committee's weights.
- **Q**: the quorum weight, ⌊2W/3⌋ + 1.
- **f**: the seat fault bound, ⌊(n − 1)/3⌋.
- **Seat**: one committee member, counted as one regardless of weight.
- **Byzantine weight B**: the total weight of members that deviate from the protocol. The safety and liveness assumption is 3B < W.
- **Top-f weight**: the sum of the f largest weights.
- **Subject**: CW's `Subject` for a vote: the encoded `Proposal` for notarize and finalize, the encoded `Round` for nullify (CW `consensus/src/simplex/scheme/mod.rs:98-116`).
- **Local certificate**: a certificate a node assembles from votes it verified itself.

## State and formats

### Commonware pin and fork

| Crate | Version | Carried as |
| --- | --- | --- |
| `commonware-consensus` | 2026.11.0 | patched copy in `vendor/commonware-consensus/`, used through `[patch.crates-io]` |
| `commonware-p2p` | 2026.11.0 | patched copy in `vendor/commonware-p2p/`, carried the same way (Patch 8) |
| every other `commonware-*` crate | 2026.11.0 | crates.io, unmodified |

`vendor/commonware-consensus/` is the published crate's source plus the patches in `vendor/commonware-consensus.patches/`, one file per patch, applied in numeric order:

| File | Patch | Upstream files touched |
| --- | --- | --- |
| `0003-local-certificates.patch` | Patch 3 | `simplex/actors/voter/actor.rs`, `simplex/actors/resolver/ingress.rs`, `simplex/actors/resolver/actor.rs`, `simplex/actors/mod.rs` |
| `0004-replay-conflicting-own-votes.patch` | Patch 4 | `simplex/actors/voter/round.rs` |
| `0005-test-only-l3-hooks.patch` | Patch 5 | `simplex/mod.rs`, `simplex/actors/resolver/actor.rs`, `simplex/actors/voter/actor.rs`, `simplex/actors/voter/ingress.rs`, `simplex/actors/voter/state.rs`; new `simplex/kestrel_test.rs` |
| `0006-skipped-verified-write-fails.patch` | Patch 6 | `marshal/core/cache.rs`; comments and a log line in `marshal/core/durability.rs` and `marshal/application/gates.rs`; its test in `marshal/standard/mod.rs` |
| `0007-gate-cap.patch` | Patch 7 | `marshal/application/gates.rs`; its tests there and in `marshal/coding/mod.rs`, with the coding tests' `gates()` accessor in `marshal/coding/marshaled.rs` |

`vendor/commonware-p2p.patches/` holds `0008-channel-frame-limit.patch` (Patch 8): `authenticated/channels.rs`, `authenticated/connection.rs` and `authenticated/lookup/network.rs`, with its tests.

Patches 1 and 2 change no upstream file. Patch 1 is a committee check plus Patch 2's weighted verification; Patch 2 is a new `certificate::Scheme` in `kestrel-consensus`, which the voter takes as a type parameter.

### Simplex namespace

The Simplex namespace is the 15 ASCII bytes `KESTREL_SIMPLEX`. CW derives the three kind namespaces by appending `_NOTARIZE`, `_NULLIFY` or `_FINALIZE` (CW `simplex/scheme/mod.rs:142-175`). Chain separation does not rely on the namespace: the composite context binds the chain ID, protocol version and role `vote` into both halves (crypto spec C1, C4).

### Committee

Consensus takes the committee as the wallet-trust spec's committee record (members `suite ‖ public key [1,344] ‖ weight u64`, ascending keys). Consensus accepts a committee only under W1, which is stricter than the record's own checks (count 1–128, weights ≥ 1).

### Keys and signatures

| Type | Bytes | Encoding |
| --- | --- | --- |
| `ValidatorKey` (participant identity and vote key) | 1,344 | the composite public key (crypto spec) |
| `VoteSignature` | 2,484 | the composite signature (crypto spec) |

`ValidatorKey` orders by its bytes, so CW's `Set<ValidatorKey>` puts members in the committee record's order and a signer index is a position in that record.

### Vote message

A vote signs M = varint(len(kind_namespace)) ‖ kind_namespace ‖ subject under ctx(`vote`, chain_id) (crypto spec C4). On the wire a vote is CW's encoding: the subject, then the attestation `signer` (CW `Participant`, varint) ‖ `VoteSignature` (CW `simplex/types.rs`, `cryptography/src/certificate.rs:136-150`). A notarize or finalize vote is about 2.6 KB.

### Certificate

```
certificate = bit_count  u64 BE         (= n)
            ‖ bitmap     ⌈n/8⌉ bytes    bit i = byte ⌊i/8⌋, value 1 << (i mod 8); trailing bits zero
            ‖ k          varint (u32)   = number of set bits
            ‖ signatures k × 2,484      in ascending signer index
```

This is CW's `Signers` bitmap followed by a length-prefixed vector, the layout of CW's Ed25519 certificate with composite signatures (CW `cryptography/src/certificate.rs:812-842`, `utils/src/bitmap/mod.rs:928-966`, `cryptography/src/ed25519/certificate/mod.rs:356-395`). Decoding is bounded by the committee size: `bit_count` ≤ n and k ≤ n, checked before any allocation, and the decoder rejects non-zero trailing bits and k different from the number of set bits.

| | n = 7 | n = 13 | n = 20 |
| --- | --- | --- | --- |
| Quorum certificate (2f + 1 signers) | 12,430 B (5) | 22,367 B (9) | 34,788 B (14) |
| Largest (n signers) | 17,398 B | 32,303 B | 49,692 B |

`max_certificate_size(n)` = 8 + ⌈n/8⌉ + 5 + 2,484 × n.

## Rules

Each rule ends with an **Evidence** line that labels every item as one of:
- *proof*: an argument written in this spec;
- *model check*: the Quint model (M), exhaustive over each instance's member subsets for M1's lemmas, randomized simulation for M3's safety;
- *test*: an implementation test, meaning a unit test, vector, fuzz target, simulation scenario or CI check.

A *code review* item is a reading of pinned CW code, not a test.

### Fork (F)

F1. **Exact source.** Each vendored tree equals its published 2026.11.0 crate (`commonware-consensus`, `commonware-p2p`) with its listed patch files applied in order, byte for byte. No other upstream file differs.
- Evidence (test): CI check `vendor-check` (for each crate: download the published crate, verify its crates.io checksum, apply the patches, compare trees).

F2. **Upstream behaviour kept.** With Kestrel's patches applied, CW's own test suites for both crates pass, except tests that assert a routine certificate broadcast, which Patch 3 removes. Each excepted test is listed in the patch file's header with the reason.
- Evidence (test): CI job `vendor-upstream-tests`.

F3. **Patch list.** Every diff against CW is listed in this spec with its reason and tests. A new diff needs a spec update and owner approval first.

### Patch 1: stake weighting (W)

W1. **Committee admission (consensus only).** `AdmittedCommittee::admit(record)` admits an epoch's committee for consensus only if all of these hold:
- n = 3f + 1, with 4 ≤ n ≤ 127 (so n is 4, 7, 10, 13, …, 127);
- keys are distinct and strictly ascending, every weight is at least 1, and W fits in a u64;
- the **voting-power cap** holds: 3 × (top-f weight) < W. W, the top-f weight and 3 × top-f are computed in u128, so no sum or product can overflow.

Admission is separate from certificate verification. Admission is required only to build the consensus `Scheme` (V1), which takes an `AdmittedCommittee`. The weighted `CommitteeVerifier` (V1) is built from any record that passes the wallet-trust spec's E3, without admission. Admitting a committee that fails W1 returns an error naming the failed check. A node that reads such a committee from finalized state stops: finalized state that breaks a consensus rule is corruption.
- Evidence (test):
  - unit tests:
    - `committee_rejects_n_not_3f1`;
    - `committee_rejects_cap_violation` (3 × top-f = W and = W + 1);
    - `committee_rejects_zero_weight`, `committee_rejects_duplicate_key`, `committee_rejects_weight_overflow`;
    - `committee_cap_near_u64_max`: W = u64::MAX and u64::MAX − 1, with top-f weights on both sides of W/3, checked against exact arithmetic; it would fail if any sum or product were computed in u64;
    - `scheme_requires_admitted_committee`;
  - vectors `vectors/committee-*.json`.

W2. **Quorum.** Q = ⌊2W/3⌋ + 1, computed in u128. A set of distinct members reaches quorum when its summed weight is at least Q. Q > 2W/3, and W − Q < W/3.
- Evidence (test): unit test `quorum_formula` (W = 1 … 10,000 against exact rational arithmetic, and W = u64::MAX); vectors `vectors/quorum.json`.

W3. **Weight and seats agree under W1.** For every committee that passes W1 and every set S of members:
- S reaches quorum if and only if |S| ≥ 2f + 1;
- if S weighs less than W/3, then |S| ≤ f;
- for every Byzantine set B with 3B < W and every quorum S, S holds at least f + 1 honest seats.

**Proof.** Write w(S) for the summed weight of S and T for the top-f weight (the sum of the f largest weights). Any set of at most f seats weighs at most T, because weights are positive. W1 gives 3T < W, so T < W/3. Weights are integers, so for any integer x: x < 2W/3 implies x < Q, and x > 2W/3 implies x ≥ ⌊2W/3⌋ + 1 = Q (W2).
1. *At most 2f seats never reach quorum.* Split them into two groups of at most f seats. Each group weighs at most T < W/3, so together they weigh less than 2W/3, hence less than Q. So every quorum has at least 2f + 1 seats.
2. *2f + 1 seats always reach quorum.* Their complement has n − (2f + 1) = f seats (this is where n = 3f + 1 is used), weighing at most T < W/3. So the 2f + 1 seats weigh more than W − W/3 = 2W/3, hence at least Q. With step 1, and because a superset of a quorum is a quorum (weights are positive): w(S) ≥ Q ⇔ |S| ≥ 2f + 1.
3. *f + 1 or more seats weigh more than W/3.* Their complement has at most 2f seats, which weigh less than 2W/3 by step 1. So any set weighing less than W/3 has at most f seats; in particular a Byzantine set B with 3B < W has at most f seats.
4. *Every quorum holds f + 1 honest seats.* A quorum has at least 2f + 1 seats (step 1), and at most f are Byzantine (step 3).

Both conditions are needed:
- Without the cap, counts and weights disagree. For example, n = 4 (f = 1) with weights 2, 1, 1, 1: W = 5, Q = 4, and the three light seats are 2f + 1 = 3 seats weighing 3 < Q. CW's batcher would then try to assemble a certificate that V6 refuses, and its `expect` (CW `actors/batcher/verifier.rs:219`) would panic.
- Without n = 3f + 1, step 2's complement is larger than f. For example, n = 8 (f = 2) with three light Byzantine seats: a quorum can hold fewer than f + 1 honest seats, and B2's reconstruction bound fails.

Consequence: under W1, every count-based threshold CW ships (2f + 1 = n − f seats for a quorum, f + 1 for reconstruction) makes the same decision as the weight rule, so Patch 1 needs no change to CW's voter or batcher (W5).
- Evidence:
  - proof (above);
  - model check, exhaustive per instance: Quint lemmas `QuorumIffSeats`, `LightSetsAreSmall`, `HonestShards` (M1);
  - test: unit test `seats_agree_with_weight` (exhaustive over every committee with n ∈ {4, 7} and weights 1–6, and 100,000 random committees with n ∈ {10, 13, 31, 127} that pass W1).

W4. **Acceptance is weighed.** Every check that accepts a certificate, on validators and in wallets, sums signer weights against Q (V5). No acceptance check counts seats. This holds for every committee record a verifier is handed, including records that break W1, which a wallet's E3 check would still accept: validators and wallets run the same `CommitteeVerifier` (V1).
- Evidence (test): V5's tests and vectors; `wallet_verifier_accepts_e3_committee_breaking_w1`.

W5. **Count-based sites left as shipped.** These CW sites count seats, and each stays unchanged. Two different properties justify them:
- *Quorum equivalence* (W3 steps 1–2): a seat-count quorum decision is exactly the weight decision. This covers the batcher and the skip gate.
- *Reconstruction sufficiency* (W3 step 4): every notarization's signers include f + 1 honest members holding distinct valid shards, so `minimum_shards` = f + 1 makes reconstruction *possible*. It does not make it *guaranteed*: that needs those holders to stay up and their shards to arrive (B2). The coding threshold is not a quorum decision, and the equivalence says nothing about it.

| Site | What it counts | Why it is correct under W1 |
| --- | --- | --- |
| Batcher quorum for readiness and assembly (CW `actors/batcher/round.rs:93`; `verifier.rs:113-125`, `159`, `181`, `216-220`) | 2f + 1 distinct signers, pending and verified separately | quorum equivalence: 2f + 1 seats ⇔ weight ≥ Q, so a count quorum always assembles under V6 and the `expect` at `verifier.rs:219` never fires |
| Skip gate (CW `actors/batcher/actor.rs:135-140`, `214-235`) | 2f + 1 recently active seats including itself | quorum equivalence |
| Coding threshold (CW `marshal/coding/types.rs:596-611`) | `minimum_shards` = f + 1 | reconstruction sufficiency, not equivalence: f + 1 honest shard holders exist in every notarization (W3 step 4); B2 says when reconstruction is guaranteed |
| Leader rotation (CW `simplex/elector.rs:312-320`, `410`) | round-robin over seats | rotation may count seats |
| Skip budget (CW `simplex/engine.rs:59-61`) | n terms | a resource limit |
| Encoding bounds (CW `marshal/limits.rs`, `Signers` decoding) | n | resource limits |

CW Simplex has no f + 1 honest-witness threshold: apart from the coding threshold above, the only fault-model calls on Simplex and marshal paths are the two batcher sites above and the stock schemes, which Kestrel does not use (CW `cryptography/src/ed25519/certificate/mod.rs:201`, `222`). Any later threshold that must contain an honest member uses weight W − Q + 1 (> B by W2).
- Evidence: proof (W3); test: T2 (skewed weights at n = 7 and 13), T3 (f and f + 1 seats cut off), twins T1; code review: the list above, checked against `grep -rn 'quorum\|max_faults\|participants().len()'` at CW.

W6. **Weights are frozen per epoch.** A scheme is built once per epoch from that epoch's committee and never changes. A vote or certificate for epoch e is checked only against epoch e's committee (CW `Provider::scoped`).
- Evidence (test): T7 (epoch boundary with changed weights).

### Patch 2: post-quantum votes (V)

V1. **One verifier, one scheme.** There are two types, with a single verification path:
- `kestrel_consensus::scheme::CommitteeVerifier` implements CW's `certificate::Verifier` (CW `cryptography/src/certificate.rs:246-385`). It holds the committee's keys and weights and Q, and does all of V4–V7's checking. It is built from any committee record that passes the wallet-trust spec's E3 (1–128 members, distinct ascending keys, weights ≥ 1, W fits a u64), with no W1 admission check. Wallets verify with it directly (wallet-trust E2, through CW's `Finalization::verify`, which takes a `Verifier`; CW `simplex/types.rs:1551-1568`).
- `kestrel_consensus::scheme::Scheme` implements `certificate::Scheme` (`certificate.rs:386-494`). It is a `CommitteeVerifier` plus this node's signing key, and is built only from an `AdmittedCommittee` (W1). Its `Verifier` methods delegate to its `CommitteeVerifier`, so validators and wallets run the same weighted code.

Both use `Subject` = CW's Simplex subject, `Faults` = `N3f1` (required by CW's Simplex bound, `simplex/scheme/mod.rs:118-140`, and used by no Kestrel acceptance path), `PublicKey` = `ValidatorKey`, `Signature` = `VoteSignature` and `Certificate` as in State and formats. It is attributable (`is_attributable` = true) and not batchable (`is_batchable` = false).
- Evidence (test): `wallet_verifier_accepts_e3_committee_breaking_w1` (a verifier built for an uncapped committee and for n ≠ 3f + 1 weighs signers correctly on V5's vectors); `scheme_and_verifier_agree` (property test: for random committees and certificates, `Scheme` and `CommitteeVerifier` return the same verdict); `kestrel-consensus` scheme tests mirroring CW's per-scheme cases in `simplex/types.rs` (round trips, wrong namespace, wrong scheme, insufficient signers, conflicting-vote detection), and the simulation suite, which runs the voter and batcher with this scheme.

V2. **Signing.** `sign(subject)` returns `None` when this node is not a member. Otherwise it signs C4's M with the node's `CompositeSigningKey` of purpose `ValidatorConsensus`, role `vote`, the chain ID, deterministically (crypto spec, decision 0003), and returns the attestation with this node's index. Signing the same subject twice gives identical bytes, as CW requires (CW `simplex/config.rs:158-160`).
- Evidence (test): unit tests `sign_is_deterministic`, `sign_returns_none_for_non_member`; vectors `vectors/vote-*.json` (one per kind: subject, M, signature).

V3. **Kinds stay apart.** A signature made for one kind never verifies as another kind, another chain, another epoch or another view.
- Evidence (test): unit test `vote_kind_and_round_separation`; crypto vector `context-separation.json`.

V4. **Attestation verification.** An attestation is valid only if its signer index is below n and its signature verifies, with both halves, under that member's key, C4's M for the subject and ctx(`vote`, chain_id), using the crypto spec's canonical decoding. Anything else is invalid, and CW's batcher blocks the sender as shipped.
- Evidence (test): unit tests `attestation_rejects_index_out_of_range`, `attestation_rejects_noncanonical_signature` (the crypto spec's non-canonical vectors as vote signatures), `attestation_rejects_other_member_key`.

V5. **Certificate verification (the weighted check).** `verify_certificate` accepts a certificate for a subject only if, in this order, cheapest first:
1. `bit_count` = n;
2. k equals the number of set bits, and k ≥ 1;
3. the summed weight of the set bits is at least Q;
4. every signature verifies under V4 for its signer.

Steps 1–3 run before any signature is checked. `verify_certificates` checks each certificate on its own and returns the same verdict as calling `verify_certificate` on each. The scheme never infers acceptance from the signer count.
- Evidence (test): unit tests `certificate_accepts_exact_quorum_weight`, `certificate_rejects_weight_q_minus_1`, `certificate_rejects_count_quorum_below_weight` (a committee that breaks W1's cap, with 2f + 1 light signers below Q), `certificate_accepts_weight_quorum_below_count` (2f heavy signers above Q, also breaking the cap), `certificate_rejects_bitmap_length_mismatch`, `certificate_rejects_count_mismatch`, `certificate_rejects_trailing_bits`, `certificate_rejects_one_bad_signature`, `certificate_rejects_other_subject`; vectors `vectors/finalization-reject-weight-*.json` and `finalization-accept-*.json`, which the wallet-trust spec's E2 uses.

V6. **Assembly.** `assemble` builds a certificate from attestations without verifying them (CW's contract, `certificate.rs:473-487`): it rejects an unknown signer or a duplicate signer, sorts by signer index, and returns `InsufficientAttestations` unless the signers' weight is at least Q. `optimistic_assemble` is CW's `verify_then_assemble` (`certificate.rs:501-543`), as for CW's non-batchable Ed25519 scheme. A set of attestations that each pass V4 and reach Q always assembles into a certificate that passes V5.
- Evidence (test): unit tests `assemble_requires_weight`, `assemble_rejects_duplicate_and_unknown`, `assembled_quorum_verifies` (property test over random W1 committees and signer sets).

V7. **Bounded decoding.** The certificate codec config is n: decoding rejects `bit_count` > n or k > n before allocating, and `max_certificate_size(n)` is the formula above. A vote decodes only as one 2,484-byte signature.
- Evidence (test): unit test `certificate_decode_bounds`; fuzz target `consensus_certificate_decode`.

V8. **Identity key.** `ValidatorKey` is the participant identity CW's p2p and Simplex use (CW `simplex/config.rs:150-157`). Its CW `Verifier::verify(namespace, msg, sig)` is the handshake spec's I1 (a handshake-role composite signature under the process chain), from M1 PR 9b; no S1 path calls it (the simulated network does not authenticate, and votes are checked by V4).
- Evidence (test): handshake spec I1's tests.

V9. **No seed and no VRF.** Leader election is CW's `RoundRobin` with rotating terms, pinned in O-C6. The scheme carries no randomness beacon.

V10. **Equivocation is judged by message.** Conflicting votes are defined only by the signer spec's D4 table (adopted below). CW's batcher raises evidence by comparing proposals and only blocks the sender when one subject arrives with different bytes (CW `actors/batcher/round.rs:262-270`, `302-306`, `336-344`); under V2 an honest node never sends one subject twice with different bytes.
- Evidence (test): signer spec T15; unit test `same_subject_other_bytes_is_not_evidence`; simulation `v10_same_subject_other_bytes_is_not_evidence` (through CW's batcher and reporter, for three invalid re-encodings and a second valid hedged signature: no evidence reported, valid or not, and every member blocks the sender at the same-subject comparison).

V11. **Vote IDs.** A vote's ID is crypto spec I1's `message_id(ctx(vote, chain_id), M)`; it never includes signature bytes.
- Evidence (test): crypto spec test `vote_kind_separation`.

### Patch 3: local certificates (L)

L1. **No routine certificate broadcast.** The voter's broadcast phase no longer sends the notarization, nullification or finalization it built (CW `actors/voter/actor.rs:1013-1039`). It still journals them, reports them to the application and gives them to the resolver, exactly as shipped. Each node assembles its own certificates from votes it verified (Patch 2).
- Evidence (test): unit test `no_routine_certificate_broadcast` (certificate-channel traffic in a healthy run is zero); T10 bandwidth comparison against unpatched CW.

L2. **Nullify retry keeps its entry certificate.** On a nullify retry the voter still sends the best certificate for entering its current view (CW `actor.rs:999-1007`, `594-615`; `state.rs:576`), unchanged.
- Evidence (test): CW test suite (F2); T4.

L3. **Stalled-view fetch, at most one per node.** Whenever a `timeout` in its current view v constructs a nullify, on the first attempt and on every retry (decision 0049), the voter sends its resolver a new mailbox message, `Stalled { view: v }`. The resolver keeps **at most one** stalled-view ask open per node, over all views. The ask is `Ask { kind: Nullification, until: Until::Stalled }`, using a new `Until` variant (CW `actors/mod.rs:16-79`). On `Stalled { view: v }` the resolver:
1. retires every stalled ask with a key below v;
2. then fetches key v with a stalled ask, unless v is already settled (`resolver/state.rs:285-303`) or a stalled ask for v is open.

The voter's current view only rises within an epoch, so stalled views only rise too, and the resolver ignores a `Stalled` at or below the last view it accepted. Each epoch builds a new engine, and so a new resolver, and its views restart; the new resolver accepts its first stall at any view. The retire predicate "stalled and key below the bound" is therefore monotonic, as CW's `retire` requires (`resolver/actor.rs:265-275`). A new stalled ask replaces the old one.

Both queues stay bounded under backpressure:
- **Retirements.** At most one stalled-ask retirement is pending in CW's resolver mailbox, whose overflow keeps every retain predicate (CW `resolver/src/ingress.rs:202-209`). The predicate reads a shared bound, the last accepted stalled view, when the resolver applies it, so a later stall raises the bound instead of queueing another retirement. The fetch for the new view opens only once that retirement has been applied, which the resolver signals by dropping the predicate. A deferred fetch opens when the signal arrives, or at the voter's next repeated `Stalled`.
- **Messages.** In the voter-to-resolver mailbox's overflow queue, a `Stalled` message replaces any queued `Stalled` message with a lower view (`resolver/ingress.rs:129-137`), so that queue also holds at most one.

A stalled ask also retires exactly as CW's ancestry asks do:
- a covering nullification of v settles it (`Effect::Settled`);
- a finalization at or above v retires it (`Effect::Finalized`);
- a floor raise does not retire it.

These are the patch's only resolver changes: the message, the `Until` variant, the handler, the overflow rule and one counter. The counter, `kestrel_l3_recovered_total{kind}` (kind: `notarization`, `nullification` or `finalization`), counts the first valid certificate delivered for each stalled ask while that ask is still unsettled. This is judged before the reply is applied, whatever other asks share the key. Repeated answers, and answers that arrive after the ask settled, are not counted. It tells operators how often a node recovered through L3, and T3–T6 assert on it. The exported name carries the runtime's context prefix. Everything else is CW as shipped:
- **The request.** It is keyed by v and sent untargeted, to any peer, like CW's other untargeted fetches (`resolver/actor.rs:303-341`).
- **The answer.** Peers reply with `produce(v)` (`resolver/state.rs:325-348`): a finalization at or above v, else the certified notarization of v, else a nullification covering v, else their certified floor if v is at or below it.
- **Delivery.** The reply is verified (`validate`, `resolver/actor.rs:343`, with V5) and handed to the voter as a recovered certificate (`resolver/actor.rs:469`). The voter admits a certificate from any retained view, including views ahead of its own (`voter/actor.rs:899-929`). A finalization or nullification moves it on at once; a notarization moves it on once certified (CW `simplex/mod.rs:83-89`). A floor above v also raises the resolver's highest seen view, so CW's background scan then fetches any nullifications still missing below it (`resolver/state.rs:376-395`).
- **Cost.** If the node leaves v on a notarization, the stalled ask stays open. It is retried at CW's `fetch_retry_delay`, at one certificate from one peer per retry, until the next finalization or a later stall replaces it. With the bound, that is at most one such request per node at any time, even across a long period without finalization.
- **What the shipped resolver lacks.** CW's resolver serves the right certificate for any view, but nothing in CW asks it for the current view of a node that is sufficiently behind:
  1. The background scan requests only views below the highest view the resolver has seen in a certificate (`resolver/state.rs:382`, `anchor < self.current_view`). That view rises only with certificates the node already holds.
  2. Ancestry requests are made only for a proposal or certification candidate the node holds (`voter/actor.rs:470-481`, `1246-1250`), and always for a view below it. A node only a little behind still receives live votes: with the pinned rotating terms (O-C6) it buffers votes up to v + 3. But a node that joins late and lacks its current view's leader vote, any certificate naming that view's proposal, and an already verified quorum cannot verify the view's notarize or finalize votes, so it cannot assemble its notarization or finalization. Votes buffered for later views wait until it enters them (decision 0049). A node *sufficiently behind*, meaning its peers are past v + 3, drops their votes and proposals and holds nothing above v. Forwarding (`ForwardPolicy`) sends blocks, never certificates.
  3. In stock CW, the way out is the certificate broadcast (`voter/actor.rs:1013-1039`), which L1 removes. The entry certificate on the nullify retry (L2) helps only when the nodes holding the certificate are stalled and retrying too. It does not help when the nodes ahead hold a quorum and keep finalizing, because they never time out.

  Case 3 is the ordinary one: a validator restarting after a crash, reconnecting after a partition, or joining late finds the others well ahead and finalizing without it.
- **Recovery (proof, under assumptions; no time bound is claimed).** Assume:
  - **A1:** after some point every honest-to-honest resolver request and response is delivered, and CW's resolver engine keeps retrying an open ask, across peers, until it retires;
  - **A2:** honest members hold every certificate they assembled, and serve it through `produce` until a finalization at or above it is held;
  - **A3:** certification is deterministic and eventually completes at every honest node for a certifiable notarization (CW `simplex/mod.rs:117-120`).

  Take a node stalled in v while some honest member holds a finalization or nullification of a view at or above v, or a certified notarization of one. It keeps timing out in v, so it holds a stalled ask for v (or for a later view it has already reached). By A1 and A2, an honest peer eventually answers with one of those certificates; it passes V5, and the node leaves v (for a notarization, after certifying it, by A3). If no honest member holds such a certificate, all honest members are at or below v. Each one's own retry then either reaches a peer's floor the same way, or all of them reach v, where honest weight ≥ Q forms a notarization or nullification locally. Recovery latency is measured, not bounded: T11 reports it.
- Evidence:
  - proof (recovery, above);
  - test:
    - unit tests:
      - `stalled_view_requests_current_view`: the first nullify in v sends `Stalled`, and so does each retry; the resolver fetches key v once;
      - `stalled_ask_replaced_by_higher_view`;
      - `stalled_ask_settles_on_nullification`;
      - `stalled_ask_retires_on_finalization`;
      - `stalled_messages_coalesce_in_overflow`;
      - `stalled_asks_bounded_without_finalization`: 10,000 consecutive stalls, each left on a notarization, none settled and nothing finalized; after every step at most one stalled ask is open and the resolver's open fetches do not grow;
      - `stalled_view_restarts_with_new_epoch`: after a stall at view 50, a new epoch's resolver accepts its first stall at view 1;
      - `stalled_recovery_counted_once_per_ask`: the counter counts the first certificate delivered for each stalled ask, by kind, and nothing delivered for other asks;
      - `stalled_recovery_counts_only_unsettled_asks`: a reply after the stalled ask settled is not counted, nor one on a mixed key whose stalled ask is settled; one on a mixed key whose stalled ask is open is; a finalization is labelled `finalization`;
      - `stalled_retirements_coalesce_under_backpressure`: 1,000 rising stalls into the real resolver engine's mailbox while the engine is stopped queue at most one stalled-ask retirement; once it drains, the engine tracks one fetch;
    - simulations: T3–T6's L3 recovery checks, T17 (the bound over a long period without finalization), and `m1_staggered_start` (a member that starts after its first view's leader voted is voting within 3 s).

L4. **Missing certificates are fetched.** Every certificate a node needs and lacks (a proposal's parent, a nullification gap, its current view under L3) is fetched through CW's resolver; no other path exists.
- Evidence (test): T3–T6, T17.

L5. **Boundary evidence.** Each epoch's last finalization is kept (wallet-trust spec RT3). Patch 3 does not change what is stored, only what is broadcast.
- Evidence (test): T7.

### Patch 4: stop on conflicting own votes at replay (R)

- **Where:** `Round::replay` in `consensus/src/simplex/actors/voter/round.rs:806-845`.
- **Why:** the voter never journals two own notarizes, or two own finalizes, with different proposals for one view. Such a pair is corruption, and the hard rule says corruption stops the node. As pinned, replay ignores a second notarize proposal with a warning (`slot.rs:105-118`) and does not compare finalizes (`round.rs:833-845`). Decision 0010.

R1. The round keeps the proposal of the first replayed own notarize and of the first replayed own finalize. A later replayed own notarize or finalize for that round with a different proposal panics, which stops the node (`catch_panics` false). The same proposal replayed twice is allowed.

R2. Certificates are not compared with own votes, so a replayed certificate for another proposal is not a conflict.

R3. **Scope:** the rounds replay restores. Artifacts at or below the replay floor are skipped before `replay` (`actor.rs:1129-1131`). Those views are finalized and never signed again.

- Evidence (test): `replay_conflicting_own_notarize_panics` and `replay_conflicting_own_finalize_panics`, each pair in both orders; `replay_same_own_vote_twice_ok`; `replay_own_notarize_with_other_certificate_ok`; T13.
- **Upstream:** issue draft 3 below. Kestrel drops the patch when upstream merges an equivalent check.

### Patch 5: test-only simulation hooks (H)

- **Where:** a new module `simplex/kestrel_test.rs`; calls in Patch 3's resolver (`stalled`, `admit_stalled`, `retire`, `count_recovery`, delivery), in the voter (start, applying a certificate message, certification, journal sync, `enter_view`), and a test-only `reply` field on the voter's certificate message. All compiled only under `cfg(any(test, all(feature = "mocks", debug_assertions)))`.
- **Why:** the L3 recovery checks need a run with L3 off on the same seed, and must show that a reply counted for a stalled ask caused the voter's exit from its view. T17 must count open stalled asks directly, and T6 must crash at exact points around writes. None of this is visible from outside the engine.

H1. **Test-only, scoped to simulation runs.** The hooks compile only into Commonware's own tests and into debug builds with Commonware's `mocks` feature, which `kestrel-sim` enables as a dev-dependency. Every hook is inert outside `kestrel_test::capture`, which only the simulation's tests call: it records nothing, switches nothing and halts nothing, so the engine behaves exactly as Patches 3 and 4 leave it. Inside a capture every log has a fixed maximum size (65,536 events; 4,096 bookkeeping entries across signers). What does not fit is counted as dropped, and a check fails on any drop. There is no new feature: a new one would be undeclared in Commonware's own workspace, where F2's upstream suite runs. The hooks are never a runtime option. The node has no Commonware dependency yet; once it gains one, M1's CI check (STATUS) enforces that node builds, release and joint debug, enable no Commonware `mocks` and so contain none of these hooks.
- Evidence (test): the upstream suite (F2) passes with them; `kestrel_test::tests::inert_outside_capture` and `capped`.

H2. **Ordered trace.** Inside a capture, one per-thread log records, in order:
- each voter's start, before it replays its journal;
- each stalled-view report the resolver receives, before acting on it;
- each reply the resolver counts in `kestrel_l3_recovered_total`, with a fresh reply id. The id tags the voter message that carries the reply, which the resolver sends at once, without yielding;
- each view transition the voter makes (`enter_view`), replay included, with the reply id whose message the voter was applying when it moved. Applying covers a nullification or finalization directly, and a notarization through the certification that follows it.
- Evidence (test): T3–T6 and T17 read it; `kestrel_open_stalled_asks_follow_verdict_and_retirement` checks the tag.

H3. **L3 off.** In `kestrel_test::capture(false, ..)`, every resolver on the thread ignores its voter's stalled-view reports after logging them, so no stalled-view ask is made. Everything else in Patch 3 is unchanged.
- Evidence (test): the L3-off runs of T3–T6's recovery checks. They fail (the node leaves its view) with the switch disabled.

H4. **Open stalled asks.** Inside a capture, the resolver counts a stalled-ask subscriber open from the fetch that adds it until Commonware's resolver removes it, mirroring its rules: the delivery that carried it is ruled complete, its verdict is dropped, the key is ignored, or a retirement removes it. The count does not fall when a reply arrives and still awaits the verdict.
- Evidence (test): `kestrel_open_stalled_asks_follow_verdict_and_retirement`; T17.

H5. **Crash points.** Inside a capture, a test may arm one named point per signer. A signer that reaches its armed point halts there for good, and the test kills it. The voter's points are `journal-sync-before` and `journal-sync-after`, around each vote-journal sync. The simulation's block store adds its own points through the same call (T6).
- Evidence (test): T6.

### Patch 6: a skipped block write fails (D)

D1. When marshal's cache stores nothing for a verified or notarized block, because its round is below the view prune floor or its epoch is pruned, the write's handle reports not durable. So neither the finalize gate nor certification recovery succeeds for a block that was not stored (B3; decision 0034).
- **Where:** `Manager::put_verified` and `Manager::put_notarized` in `marshal/core/cache.rs`, which check the round marshal last asked to prune to. That is at or above the archive's section-aligned floor, so the check is the stricter one.
- Evidence (test): `test_put_verified_below_floor_not_durable` (both writes: below the floor, at the floor, in a pruned epoch, and before any prune); CW's marshal suite; `kestrel-sim`'s scenarios show no liveness change.
- **Upstream:** issue draft 5 below. Kestrel drops the patch when upstream merges an equivalent change.

### Patch 7: at most 16 certification gates (E)

E1. Marshal's registry of unclaimed certification gates holds at most 16; registering one more drops the lowest round's, and a deferred verification behind it stops at its next wait. A notarized round whose gate was dropped certifies through marshal's existing restart path (F6's O5; decision 0044).
- Evidence (test): `test_gates_past_cap_drop_the_lowest_round`, `test_gate_cap_keeps_staged_block`, `test_coding_gate_cap_cancels_verification`, `test_coding_gate_cap_round_still_certifies`; CW's marshal suite; `kestrel-sim`'s coded scenarios.
- **Upstream:** issue draft 6 below. Kestrel drops the patch when upstream merges an equivalent change.

### Patch 8: a frame limit per channel (N)

N1. A channel may be registered on the authenticated transport with a frame limit of its own. A received frame whose payload is over that limit and at most `MAX_MESSAGE` is charged to its sender's rate, then dropped before the channel's queue, and the connection stays up. Everything else is as shipped: a channel without its own limit, sending, a payload over `MAX_MESSAGE`, and an envelope that does not decode (network C2; decision 0057).
- Evidence (test), in simulated time with a burst of 1: `test_deliver_drops_frame_over_channel_limit` (one byte over is dropped without an error, and the next frame waits for the rate; exactly at the limit is queued) and `test_channel_limit_is_inbound_only` (a sender with a limit delivers a frame over it to a receiver without one); CW's p2p suite, which covers `MAX_MESSAGE`; network C2's `oversized_frame_never_queued`.
- **Upstream:** Kestrel drops the patch when upstream offers an equivalent limit.

### Block path under weights (B)

B1. **Notarize.** A member votes notarize only after CW's coded checks: the commitment's context matches, and its own assigned shard is valid, after which it relays that shard to all (CW `marshal/coding/marshaled.rs:18-30`). Kestrel keeps this as shipped.

B2. **Reconstruction: when possible, when guaranteed.**
- *Possible.* Every notarization's signers include at least f + 1 honest members (W3 step 4). Each validated its own assigned shard before voting (B1), and shard indices are distinct, so f + 1 = `minimum_shards` (CW `marshal/coding/types.rs:596-611`) distinct valid shards exist among honest members.
- *Guaranteed* only while at least f + 1 of those honest holders stay up and their relayed shards reach the rebuilding node.

Otherwise (holders crash before relaying, or a leader encoded an invalid block) certification stays pending, and the view times out and is nullified, as CW documents (`marshaled.rs:67-79`). That costs liveness for one view, never safety, and such a block is never finalized (B3).
- Evidence: proof (W3 step 4); test: T6 includes runs where the honest shard holders of a notarized block are killed before relaying, which must end with that view nullified and the block not finalized. In the simulation (PR 5c) this is the availability proxy: the holders' relays and whole-block service are dropped while they stay up, since losing them for real needs more than f members down. Once the leader returns with the block, the pending certification can complete late at some members; no member but the leader votes finalize, and the block is never finalized.

B3. **Finalize.** A member votes finalize only after certification succeeds, and Kestrel's certification returns success only when the complete block has been reconstructed, executed, validated and written durably (root `CLAUDE.md`; the application side is the node spec's). So a finalization's signers include more than W/3 of honest weight (Q − B > W/3) holding the whole block on disk.
- Evidence:
  - proof: a finalization's honest signers weigh more than Q − B > W/3;
  - test:
    - `finalize_release_requires_synced_block`, checked in every simulation scenario: at the instant CW releases each finalize vote to the network (CW `voter/actor.rs:1029-1032`, after the journal sync), the sim harness checks that the block is in the simulated storage's *synced* contents, not only written. Any finalize released earlier fails the run. On the coded stack the block store is marshal's cache, and the harness reads the runtime's durable bytes for the block's index record and value (`sim/src/coded/durable.rs`). `b3_coded_kill_at_finalize_release_keeps_the_block` aborts a coded signer inside the send of its finalize and reopens its caches as a restart does;
    - T6: after each restart, every finalized block is readable from members holding more than one-third of honest weight.

B4. **Retention and repair.** Missing blocks and certificates are fetched through CW's marshal resolver as shipped. Pruning keeps what the wallet-trust spec's RT3 lists. Marshal's finalized archives are CW's prunable archives, pruned every 60 s below the store's retention b (decision 0047).
- Evidence (test): T7; unit test `marshal_pruned_on_the_store_schedule`.

### Quint model (M)

The model is `crates/consensus/quint/weighted_simplex.qnt`; how to run it is in `crates/consensus/quint/README.md`.

M1. **Committee lemmas.** For every instance, over every subset of members: two quorums share more than W/3 (`QuorumIntersection`); honest weight reaches Q when 3B < W (`HonestQuorum`); and, when W1 holds, W3's three statements (`QuorumIffSeats`, `LightSetsAreSmall`, `HonestShards`).

M2. **Protocol.** Members vote notarize, nullify and finalize as Simplex does (one notarize per view, only for a valid proposal: a notarized parent and nullifications for every skipped view; no nullify after finalize; finalize only a locally notarized proposal of a view not nullified). Certificates exist only as sets of votes a node holds whose signers weigh at least Q: no certificate is ever broadcast (Patch 3). Byzantine members sign anything; Byzantine leaders propose anything; the network delivers any vote to any subset of honest nodes, in any order, or never.

M2a. **Scope.** The model is deliberately small and is not enlarged. It assumes the configuration O-C6 pins: rotating terms (term length 1, so a nullification covers exactly one view), no optimistic views and no pipelined handoff. It also makes two simplifications:
- *Notarization stands in for certification.* A node may finalize, and build on, any notarization it holds.
- *The same-term finalize gate and parent-readiness gates are omitted.*

Removing a restriction on honest nodes only adds behaviours, so the safety checks cover a superset of those behaviours. The pinned transitions the model leaves out, and what covers each instead:

| Omitted pinned transition | CW code | Covered by (test) |
| --- | --- | --- |
| Certification: async `certify`, failure treated as a timeout, refusal to build on an uncertified notarization | `simplex/mod.rs:51-56`, `91-120`; `voter/state.rs:1349`; `voter/actor.rs:646`, `1246-1270` | T16 (upstream suite), T6, B2's T6 runs, T1 twins |
| Parent readiness: verify waits for a certified (or finalized) parent and covering nullifications | `voter/state.rs:1173-1251` | T16, T4, T1 |
| Finalize withheld after observing the leader equivocate | `simplex/mod.rs:52-55` | T16, T1 |
| Same-term finalize gate, stall timeout, optimistic validation, pipelined handoff (stable leaders) | `simplex/mod.rs:191-337`; `elector.rs:77-100` | Not reachable: pinned off by O-C6, which `engine_config_is_pinned` (unit test) asserts |
| Fast-forward on a certificate from a future view (joining) | `simplex/mod.rs:83-89`; `voter/actor.rs:899-929` | T3–T6 L3 recovery checks, T5, T1 |
| Certificate transfer (L2 entry certificates, resolver fetches); in the model a node holds a certificate only by holding its votes | `voter/actor.rs:999-1006`; `resolver/` | T3–T6, T17 |
| Timeouts, skip policy, leader `nullify` as timeout (the model lets honest nodes nullify at any time, a superset) | `simplex/mod.rs:33-35`, `70-77`; `config.rs:44-56` | T8, T9, T16 |
| Epochs and reconfiguration | `Provider::scoped` | T7 |
| Journaling, crash and replay | `voter/actor.rs:1100-1190` | T6, T13, signer spec tests |
| Coded block dissemination | `marshal/coding/` | B2, B3 tests, T6 |

M3. **Safety.** Over everything ever signed: at most one notarized proposal per view (`UniqueNotarization`); no view both finalized and nullified (`NoFinalizeAndNullify`); every finalized proposal is notarized (`FinalizedIsNotarized`); every later notarized proposal descends through the finalized view (`NoSkipOfFinalized`). Together these give agreement on the finalized chain.

M3 holds for the model's configurations only. It is a *randomized model check*, not a proof: it samples runs (M5) and cannot rule out an unsampled counterexample.

M4. **Checks and controls.** Instances: n = 4 equal weights; n = 4 and n = 7 skewed under the cap with the heaviest members Byzantine; n = 5 with the cap broken (safety must hold, M1's cap lemmas do not apply); and a negative control with half the weight Byzantine, where the simulator must find a violation. Witness counts show the runs reach finalizations, finalizations over nullified views, honest votes split between two proposals and Byzantine equivocation.

M5. **Runs.** Spec-stage runs use 5,000 samples per instance, seed 0x5151, with a 10-minute cap each. Every instance must finish no violation (the negative control must find one), and every witness must be observed at least once. The nightly CI job (`quint-model`) repeats them at 100,000 samples, with seed 0x5151 + the run number, and enforces the same conditions. Its negative control passes only when Quint reports an actual `Safety` violation (`[violation]` and `Invariant violated` in its output); any other non-zero exit fails it. Recorded 2026-12-09 (Quint 0.35.0, Rust backend, one core per run):

| Instance | Samples | Seed | Max steps | Wall time | Result |
| --- | --- | --- | --- | --- | --- |
| `n4_equal` | 5,000 | 0x5151 | 60 | 178 s | no violation; all four witnesses observed |
| `n4_skewed` | 5,000 | 0x5151 | 60 | 191 s | no violation; all four witnesses observed |
| `n5_uncapped` | 5,000 | 0x5151 | 60 | 190 s | no violation; all four witnesses observed |
| `n7_skewed` | 5,000 | 0x5151 | 80 | 334 s | no violation; all four witnesses observed (only 5 finalizations over a nullified view) |
| `n4_too_byzantine` | up to 5,000 | 0x5151 | 60 | 1 s | violation found, as required |

`n7_skewed` needs 80 steps: at 60 it reached no finalization over a nullified view. Witness counts are in the README. Bounded model checking (`quint verify`, Apalache) runs on the model, but it is not a gate: on `n4_equal` and `n4_skewed`, `Safety` holds to depth 4 (about 30 s), and depth 5 does not finish in 10 minutes. A finalization needs at least 7 steps, so it adds nothing beyond the random runs.

### Requirements carried from the signer spec

- **Deterministic votes.** Patch 2 signs deterministically (FIPS 204 deterministic ML-DSA; Ed25519). A retry, which CW re-signs (`consensus/src/simplex/actors/voter/state.rs:545-566`), produces identical bytes, as CW requires (`config.rs:158-160`). Decision 0003. (V2)
- **Conflict table.** Equivocation is defined only by the signer spec's D4 table, which this spec adopts verbatim. The table is keyed by vote kind byte (`0` notarize, `1` nullify, `2` finalize; `consensus/src/simplex/types.rs:227-242`). It compares votes within one view slot (chain, epoch, view) by (kind, canonically decoded subject), requires canonical Ed25519 point decoding and canonical ML-DSA decoding, and never treats two encodings of one subject as evidence. (V4, V10)
- **Stop on conflicting own votes at replay.** Patch 4; the signer spec's J4 relies on it.
- **No proposer signature.** A leader commits only through its notarize vote. CW may send a different payload for the same round after a crash (`consensus/src/simplex/mod.rs:886-891`). Decision 0002.
- **One partition per chain and epoch.** The voter partition is `voter-<chain_id, 64 hex>-<epoch>` (`config.rs:208-212`). The runtime keeps `catch_panics` false, so a voter panic propagates and stops the node (`runtime/src/tokio/runtime.rs:183`, `runtime/src/utils/handle.rs:559-620`).
- **Platforms.** Validators run on Linux, or on Windows under WSL2. CW's tokio storage does not build on Windows (decision 0008).

## Failure handling

| Event | Behaviour |
| --- | --- |
| Committee breaks W1 at admission | Error naming the check; a committee from finalized state that breaks W1 stops the node. Verification of a record passing E3 is unaffected (V1) |
| Vote with a bad signature, an unknown signer or non-canonical bytes | Invalid (V4); CW's batcher blocks the sender |
| Certificate below Q, malformed, or oversized | Rejected before any signature check (V5, V7); the sender is blocked as CW does for invalid certificates |
| A count quorum of verified votes fails to assemble | Cannot happen under W1 (W3, V6); if it did, CW's `expect` at `verifier.rs:219` panics and the node stops, which is the corruption rule |
| Two different own notarizes or finalizes for one view above the configured replay floor in the journal | Panic at replay; the node stops before live voting (Patch 4) |
| Node sufficiently behind while peers moved on | L3: one stalled-view ask per node, replaced on each later stall |
| Notarized block cannot be rebuilt | Certification stays pending, the view is nullified, the chain moves on (B2) |
| Crash mid-block | CW's journal replay; votes are durable before release (signer spec) |
| More than one-third of weight offline | The chain pauses without forking and resumes when enough return (T3) |
| Flood on a leader's link | Votes are sent with priority (CW `actor.rs:388`); a flooded leader costs at most its own views (T9) |

## Security argument

**Assumptions.** 3B < W for each epoch's committee; the crypto spec's composite is unforgeable when both halves verify; each validator's journal keeps what it reports as synced (signer spec); eventual synchrony for liveness only.

**Quorum intersection (W2, M1). Proof; also model check, exhaustive per instance.** Two quorums S₁, S₂ satisfy w(S₁ ∩ S₂) ≥ 2Q − W > 4W/3 − W = W/3 > B, so they share an honest member. Honest weight is W − B > 2W/3, so W − B ≥ Q, and honest members alone can form every certificate. These hold for every committee, with or without the cap, and only weight-based acceptance (W4, V5) is used for them.

**Seats agree with weight under W1 (W3). Proof, in rule W3.** So every seat-counted threshold CW ships decides exactly as the weight rule would, and CW's batcher, skip gate and coding threshold stay correct without a patch. The cap is the staking design's own rule ("the top f validators together must hold less than one-third", n ≥ 3f + 1); W1 adds that n = 3f + 1 exactly, which the design's launch sizes (4, 7, 10, 13) already meet.

**Safety (M3). Proof sketch, plus a randomized model check of the model's configurations (M2a, M5).** Simplex's safety argument applies with weights in place of counts: an honest member notarizes one proposal per view and never finalizes a view it nullified; by intersection, two notarizations of one view, or a finalization and a nullification of one view, would need an honest member to vote twice. A proposal that skips a view needs a nullification of that view, which cannot coexist with its finalization. Local assembly (Patch 3) changes only who holds a certificate, never which certificates can exist, because every certificate is checked by V5. The Quint model samples this with arbitrary delivery and Byzantine signers. It covers only M2a's scope, and the transitions M2a lists are covered by tests instead.

**Liveness with local certificates (L3). Proof of eventual recovery under L3's assumptions A1–A3; no time bound.** L3's recovery argument applies. Without broadcasts, recovery depends on the resolver and on certification, so this spec claims eventual recovery only. Recovery latency is a measurement (T11), not a proven bound.

**Finalized blocks are stored (B3). Proof; test at the instant of each finalize release.** A finalization's honest signers weigh more than Q − B > W/3, and each stored the whole block durably before releasing its finalize vote.

**Replay (Patch 4). Proof; tests R1–R3, T13.** A journal with two different own votes of one kind for one view is corrupt. The panic comes during replay, so the node never enters live voting on that journal. Replay may already have reported the first of the two votes (and earlier artifacts) before it reaches the conflict; the stop does not undo those reports.

## Test plan

Unit tests and vectors live in `kestrel-consensus` next to the code. Simulation scenarios live in `sim/` and run on CW's deterministic runtime and simulated network (`commonware-p2p` `simulated`, CW `p2p/src/simulated/ingress.rs:173-305`), each reproducible from its seed. CW's twins harness comes from the `mocks` feature (CW `simplex/mocks/twins.rs`).

**Checked in every scenario:** every block any honest node finalizes, at every report, lies on one chain, followed by parent digest from the highest down to genesis or the configured floor (M3; so no two different blocks are finalized at one height); no honest node releases two votes that conflict under D4, judged at every place an own vote leaves the voter (as the voter sends it, right after enqueuing it to its batcher; the batcher's reports; and replay's reports); no honest node stops except where the scenario expects it; every vote and certificate any honest node's engine reports passes V4 and V5 against the epoch's committee; no finalize vote is released before its block is synced (B3).

**L3 recovery checks (T3–T6).** Each of T3–T6 has a deterministic variant, on a fixed seed, in which only L3 can restore the lagging node:
- a test filter drops every certificate-channel message to that node, so L2's entry certificates cannot reach it;
- the node is kept sufficiently behind (L3), so CW drops its peers' live votes. T5's late member starts behind and T6's restarts behind. T3 holds the node in view v: a filter drops every vote to it at v or above until every peer has voted past v + 3. T4's Byzantine member sends it nothing from v on, so it lacks a quorum in v and the views after.

The variant asserts three things, read from Patch 5's trace (H2):
1. the node leaves its stalled view: the first view it reports stalled at or above v (v where it is held) has a view transition out of it after the report;
2. a reply counted for its stalled ask caused that transition: the voter was applying the message carrying a reply that Patch 3's resolver counted in `kestrel_l3_recovered_total{kind}` for an ask at that view, earlier in the same incarnation. The kind is the one asserted, and the node's counter for that kind is at least 1. The same certificate arriving after the voter left by another path, or a reply from before a restart, earns no credit;
3. on the same seed with L3 off (Patch 5, H3), it stalls in the same view, makes no transition out of it within 30 seconds of its first stall, and nothing is counted. The check reads transitions, not later votes.

Recovery is covered both ways:
- *by finalization*: the others keep finalizing, so peers answer with a finalization at or above v;
- *by nullification*: every node's sim application refuses certification (answers `false`) from view v on, until the lagging node has left v. No finalization or certified notarization at or above v then exists, and peers can only answer with v's nullification. The assertion is `kind = nullification`.

T5, T6 and T17 have a shorter run in pull-request CI and the spec's full length nightly (`--run-ignored only`).

**Link profile "home":** 7 or 13 validators split across North America and Europe; one-way latency 20–40 ms within a region and 45–60 ms across the Atlantic, jitter (standard deviation) 10 ms, 50 Mbps up and 300 Mbps down per validator. Fault scenarios add to it.

| Test | Scenario | Pass | Rules |
| --- | --- | --- | --- |
| T1 Twins | CW's twins campaigns against the Kestrel scheme, n = 4 (f = 1) and n = 7 (f = 2), equal and skewed weights under the cap | No safety violation in any scenario; liveness resumes after the scripted prefix | W3, W5, V5, M3 |
| T2 Skewed stakes | n = 7 weights [4, 4, 4, 4, 3, 3, 3] and n = 13 weights [13, 13, 13, 10 × 12] (both under the cap: 24 < 25 and 153 < 159); the heaviest f members offline, then the lightest f | Progress in both; finalizations carry signer sets of weight ≥ Q | W3, W5, V5 |
| T3 One-third cut off | Partition the f heaviest members (just under one-third) for 60 s, reconnect; then partition f + 1 members (over one-third) for 60 s, reconnect | f: progress continues. f + 1: after an in-flight grace period of 2 s (messages already sent may still land), no node reports, for the rest of the cut, a finalization that no node held at the end of the grace period (one node may still learn another's through L3); no fork; progress resumes after reconnecting (time reported in T11). L3 recovery check by finalization and by nullification | L3, L4, W2 |
| T4 Selective delivery | A Byzantine member sends its notarize for view v only to some honest nodes, so only they assemble the notarization, and then votes with them so they keep finalizing without the rest; repeated over the 100 views after a short warm-up (views 5–104) | In every such view, both intended recipients report its notarization and its finalization (the view was not nullified); the third honest node never notarizes it, leaves it and votes again within 4 views. L3 recovery check by finalization | L1–L4 |
| T5 Late join | One member starts 5 minutes after the rest (30 s in pull-request CI) | It catches up through L3 and marshal and votes again (time reported in T11). L3 recovery check by finalization. B4 runs on the coded stack (PR 5c): the late member receives every block any member finalized before it joined, in height order, through marshal's backfill, and finalizes new blocks; the two may overlap, since it votes while marshal is still backfilling | L3, B4 |
| T6 Kill -9 mid-block | Every 10–60 s for 30 minutes (3 minutes in pull-request CI, extended until every point is hit), crash a random member at one of Patch 5's crash points (H5), in turn: before a block write starts, after the write before its sync, after the sync before certification is answered, and just before and just after a vote-journal sync. Restart it from its storage after up to 15 s | No safety violation; every crash point is hit; while the victim is down the others finalize past their last finalization before the kill; each restart votes again (time reported in T11); at least one kill lands after a block write started and before its sync; every finalized block is held on disk by honest members over W/3; runs that kill a notarized block's honest shard holders before relaying end with that view nullified (B2, with PR 5c's coded blocks: the availability proxy, every holder's relays and whole-block service dropped and the leader killed, ends nullified with the block never finalized, also after the leader returns; a control and holder loss within f rebuild the block and finalize it everywhere). L3 recovery check by finalization and by nullification | B2, B3, L3, signer spec J1 |
| T7 Epoch boundary | Three epochs with changed weights and one changed key; prune the old epoch's partitions after the boundary | Votes for epoch e check only against e's committee; the boundary finalization is kept; pruning loses nothing later needed. Deferred (owner, 2026-12-10): no simulation-only epoch driver; T7 runs once the node's own epoch driver exists (M1/M3) | W6, L5, B4 |
| T8 Loss and jitter | Home profile with 5% message drop and 100–200 ms jitter on every link; and the same with each lost message delivered after a TCP-like retransmission timeout (the link's RFC 6298 timeout, 200 ms floor) instead of dropped | No safety violation; progress continues; report finality and missing samples. Latency is reported, not gated: the speed bars apply to healthy runs only (owner, 2026-12-10) | L3, L4 |
| T9 Flooded leader | Limit one member's links to 5 Mbps and flood its download with junk from a Byzantine member during its views | The chain continues; that leader's views cost at most one timeout each (checked view by view: each ends within the certification timeout plus 500 ms at every other honest member, with at most one nullify each); votes keep flowing (priority): every vote it sends reaches every other honest member within one leader timeout. The last is missed in the simulation at 300 payments/s (PR 5c; S1 part 2's pacing) | L3 |
| T10 Bandwidth | Healthy home profile, 7 and 13 validators, idle (empty block every 2 s) and loaded (blocks every 250 ms at 300 payments/s); same seeds with unpatched CW broadcasts (pending: the build has one vendored CW) | Report bytes sent per validator per second by channel, each validator's and the largest sender's. Fail if certificate-channel bytes are non-zero in healthy runs, or if loaded upload exceeds 25 Mbps per validator (the design's S1 pass bar) | L1 |
| T11 Finality | Same runs as T10; and T3–T6's lagging nodes | Fail unless healthy runs at 7 and 13 validators reach block finality (proposal to local finalization at each validator) p50 ≤ 0.35 s and p99 ≤ 1 s (the design's S1 pass bars), or if any finalized block's finality report or stored delivery is missing at any live validator; report p95 and, for other runs, the missing samples. Report L3 recovery latency (first stalled ask to leaving the view) p50, p99 and maximum from T3–T6 (pending, with T7). The simulation charges no CPU time, so passing is necessary for part 2, not sufficient | design pass bars, L3 |
| T12 Signer rollback | Member X's voter journal is snapshotted (non-empty) before it votes in view v. A Byzantine leader of v (twins harness) sends X proposal A, and X notarizes A. X's journal is restored to the snapshot and X is restarted without the wizard (signer spec AR3); the leader then sends X a different proposal B for v | Non-vacuous: the run fails unless X releases a vote conflicting under D4 with its earlier vote. Peers still retaining view v report it as D4 evidence naming X. No safety violation with X counted as Byzantine | signer spec AR3, D4 |
| T13 Conflicting own-vote replay | Write two different own notarizes (then finalizes) for a view above the replay floor into a member's journal, both orders. Then the same pairs exactly at and below a configured replay floor | Above the floor: that member stops at replay, before it votes; the rest continue. At and below the floor: startup completes, the member votes above the floor, and the pair produces no replay reports | R1–R3 |
| T14 Weighted acceptance | Feed every member certificates of weight Q − 1, wrong bitmap length, extra signatures, and one bad signature | Every one rejected before voting on it | V5, V7 |
| T15 Model | Quint lemmas and safety runs (M1–M5) | M5's conditions, each night in CI | M1–M5 |
| T16 Upstream suite | CW's own tests on each vendored crate | Pass except the listed broadcast tests | F2 |
| T17 Long stall without finalization | n = 7 for 30 simulated minutes (3 in pull-request CI). After minute 1, a test filter on the vote channel drops every finalize vote, so views advance on certified notarizations and nullifications but nothing finalizes. One member is cut off for 10 s every 30 s, so it stalls in many views; the cut-off view is left by notarization in some cycles and by nullification in others | No safety violation and nothing finalized while the filter holds. At every sample (each second), the cut-off member's resolver holds at most one stalled-ask subscriber open (Patch 5, H4: counted through delivery verdicts and retirement, not the fetch gauges); its stalled views only rise. Every cut makes it report a fresh stall, which it leaves within 20 s of the cut lifting. Over the run, counted replies cause its exits (H2) both by notarization and by nullification. After the filter lifts, finalization resumes and its open stalled asks fall to zero | L3 |

Fuzz targets: `consensus_certificate_decode`, `consensus_vote_decode` (nightly).

Configuration test: `engine_config_is_pinned` asserts the engine is built with O-C6's pinned leader configuration.

## Measurements (S1 part 1)

Simulated numbers come from T10 and T11 and are recorded in the pull request and in `docs/STATUS.md`, never in git as logs. Estimates for scale: each validator sends two votes per block to n − 1 peers, about 2 × 2.6 KB × (n − 1): about 31 KB per block at 7 and 62 KB at 13, so about 1 and 2 Mbps of votes at four blocks a second, before block shards.

## S1 part 2 (real home PCs, not started)

Run later, on the owner's machines and people: 7 then 13 validators on Linux and on Windows under WSL2 across North America and Europe, with the same faults as T3, T6, T8 and T9, plus wallet restore and vote priority on a saturated home uplink: block and shard traffic paced below each validator's measured uplink with Commonware's per-channel quotas, so votes do not queue behind it, measured on a saturated home link. Its pass bars are the design's (p50 block finality ≤ 0.35 s, p99 ≤ 1 s, payment p50 ≤ 0.5 s, upload ≤ 25 Mbps at 300 payments/s), for healthy links; under loss and jitter it must show safety and resumption, with latency reported. It needs its own runbook.

## Upstream issue drafts (Commonware)

### 1. Journal recovery (closes Kestrel open finding F1)

**Title:** segmented journal recovery and `Metadata` cannot tell a torn in-flight write from loss of synced data

**Body:**

At `v2026.11.0` (`2a4fd93`), `journal::segmented::variable` recovery treats any page checksum failure as a torn write. It truncates the section at the first invalid page, even when later pages in the section are valid, and recovery succeeds with only a `warn!` (`storage/src/journal/segmented/variable.rs:405-407`, `660-737`). The test `test_segmented_variable_replay_repairs_torn_interior_page_when_reached` (`variable.rs:2311-2370`) shows this: it syncs 15 items, corrupts interior page 1, and replay returns items 0–6, truncates, and `finish()` returns Ok.

The checksum failure is detected, but recovery cannot distinguish it from a torn in-flight write. The paged-blob test helper documents that "a crash during an in-flight fsync can lose an interior page while later pages persist" (`runtime/src/utils/buffer/paged/mod.rs:150-152`). So recovery also silently drops items that were durable before the last sync, for example after bit rot or a filesystem error.

For the Simplex voter this matters, because each section is a view and synced items include the node's own votes (`consensus/src/simplex/actors/voter/actor.rs:313-362`). If a synced vote is truncated and the view is still active after restart, the node can sign a conflicting vote. The voter cannot see that a repair happened.

A simple tail-only rule does not work. The voter writes sections other than the newest, for example certification results for earlier views (`actor.rs:646-666`), so a crash can legitimately tear a non-newest section.

`metadata::Metadata` has the same blind spot. When one of its two copies fails its checksum, `init` resets that copy and adopts the other, with no error (`storage/src/metadata/storage.rs:99-125`, `232-242`). A copy that was synced and later damaged is therefore indistinguishable from a copy torn by a crash mid-sync, and the store silently rolls back to the older copy's contents. Kestrel's signer record (a consensus key and its binding) syncs every write twice so that both copies match. But a crash between the two syncs, followed by damage to the newer copy, still brings back the record before that write, for example a key that was being retired.

`Metadata` also panics on a version read from disk. A copy whose checksum is valid and whose version is `u64::MAX` panics at `init` (`version.checked_add(1).expect("version overflow")`, `storage.rs:126`), and one at `u64::MAX − 1` panics at the next sync (`storage.rs:383`). Disk input should give a typed error, not a panic.

`init` also repairs before its caller can judge: it truncates and syncs a copy that fails its checksum (`storage.rs:232-242`), so a caller that would refuse the record (Kestrel refuses an empty signer record) has already lost the damaged bytes. An open that reports first and repairs only when asked would keep them for diagnosis.

**Possible directions:**
1. Record a durable synced length per section, so recovery can refuse to truncate below it.
2. Have `Recovery` report which sections it repaired, so the voter can refuse more than one. Each voter iteration writes at most one section before syncing (`actor.rs:331-334`).
3. For `Metadata`, report to the caller which copy it adopted and whether the other failed validation, so the caller can treat damage outside a crash window as corruption; and return an error, not a panic, when a stored version cannot be incremented.
4. Document the gap as a property of the journal and of `Metadata`.

We are happy to help with a patch for whichever direction you prefer.

### 2. Windows storage

**Title:** `runtime::storage::tokio` does not build on Windows

**Body:**

At `v2026.11.0` (`2a4fd93`), `runtime::storage::tokio` is gated only on `not(target_arch = "wasm32")` (`runtime/src/storage/mod.rs:161-163`). But `runtime/src/storage/tokio/blob.rs:23` imports `std::os::unix::fs::FileExt` unconditionally, and the non-Linux paths use its positional I/O (`read_exact_at`, `write_all_at`; `blob.rs:354-362`). The durability barrier already has a non-Linux branch that calls `sync_all` (`blob.rs:166-175`), which suggests Windows is meant to be supported.

We run validators on home PCs, including Windows ones, and currently ask Windows operators to use WSL2.

Would you accept Windows support for the tokio storage backend? That means:
- positional I/O through `std::os::windows::fs::FileExt` (`seek_read`/`seek_write`);
- `FlushFileBuffers` as the barrier;
- a defined directory-durability story on NTFS, because `sync_dir` (`runtime/src/storage/mod.rs:78-95`) opens the directory as a file.

We can help test on Windows 11 with NTFS, including power-cut runs.

### 3. Replay accepts conflicting own votes

**Title:** simplex voter: replay should fail on two different own notarizes or finalizes for one view

**Body:**

At `v2026.11.0` (`2a4fd93`), `Round::replay` (`consensus/src/simplex/actors/voter/round.rs:806-845`) already panics on a replayed nullify and finalize for the same view. But two own notarizes with different proposals only reach `Slot::record_verified`, which logs a warning and ignores the second (`slot.rs:105-118`). Two own finalizes are not compared at all.

The voter never journals such a pair, so finding one means the journal is corrupt. Continuing could let the node act on the wrong proposal.

Would you accept a change that:
- keeps the first replayed own notarize and own finalize proposal per round;
- panics on a later own vote of the same kind with a different proposal;
- leaves certificates out of the comparison, so the Twins case in `slot.rs` is unaffected?

We carry this as a small local patch and would be glad to upstream it with tests.

### 4. QMDB proof verification without the runtime

**Title:** storage: verify `qmdb::current` proofs without `std` or `commonware-runtime`

**Body:**

At `v2026.11.0` (`2a4fd93`), the whole `qmdb` module sits in the `std`-gated scope (`storage/src/lib.rs:19-35`), and the `std` feature enables `commonware-runtime` (`storage/Cargo.toml:62-71`). On Windows, `runtime::storage::tokio` does not build (issue 2 above). So a light client that only needs to *verify* `current::ordered` `KeyValueProof` and `ExclusionProof` (`storage/src/qmdb/current/ordered/proof.rs:59-75`, `148-164`) cannot build there.

`bmt` and `merkle` are already available without `std` (`storage/src/lib.rs:130-137`). Verification needs only those, the codec, the operation encodings and the grafting arithmetic.

We build a self-verifying CLI wallet for home users, including on Windows, and currently ask Windows users to run it under WSL2.

Would you accept a change that moves the proof types and their `verify` functions, plus the operation encodings they hash, into a module available without `std`, leaving proof generation where it is? We are happy to help with the patch and the tests.

### 5. A skipped verified write reports durable

**Title:** marshal: a block write below the prune floor reports durable without storing the block

**Body:**

At `v2026.11.0` (`2a4fd93`), `put_verified` and `put_notarized` in the cache manager return a ready `Ok` handle when the round's epoch is already pruned (`consensus/src/marshal/core/cache.rs:415`, `482`). Within a live epoch, the prunable archive ignores a put below its prune floor (`storage/src/archive/prunable/storage.rs:547-551`), and the sync handle still succeeds. Coded marshal resolves the finalize gate when the block is valid and the handle reports durable (`marshal/coding/marshaled.rs:499-507`). Certification recovery's `Mailbox::certified` has the same gap through `put_notarized`. So a voter that lags marshal's witnessed finalizations can certify, and vote finalize on, a candidate that was never stored. The block can never be finalized, since marshal prunes only behind processed finalizations, but the gate's durability promise does not hold for it.

Would you accept a change in which both writes report not durable when the round is below the round marshal last asked the view-indexed archives to prune to, or its epoch is pruned? That round is at or above the archives' section-aligned floor, and marshal needs no view below it. The gate and `Durable` comments would name both causes of a failed durability. The handle resolves to `Error::Aborted`, which `Durable::durable` maps to false, so the gate stays unresolved and nothing panics. We carry it as a small local patch with a test and would be glad to upstream it.

### 6. Certification gates bounded only by finalization

The issue and the offered PR are `docs/research/cw-dropped-verification-issue.md`, with the diff against CW main beside it (E1).

## Open questions

- **O-C1 (decided 2026-12-09):** approved by the owner. Committees are n = 3f + 1, with the f heaviest holding less than one-third of the stake, and CW's batcher stays unpatched (W1, W3 with its proof, decision 0022).
- **O-C2 (decided 2026-12-09):** the owner asked whether CW's resolver already lets a stalled node fetch what it needs once Patch 3 is in place, with L3 to be dropped if so and kept minimal if not. It does not: CW never requests the current view (L3, "What the shipped resolver lacks"). L3 was first cut to one voter call to the existing ancestry request. After Codex round 1 it carries a small resolver change (a `Stalled` message and ask), to enforce at most one stalled-view ask per node.
- **O-C3 (decided 2026-12-09):** approved by the owner. The fork is a vendored `commonware-consensus`, with one patch file per patch (F1, decision 0022). It changes the root `Cargo.toml` and adds `vendor/`.
- **O-C4 (S3):** the handshake transcript that `ValidatorKey`'s `Verifier` will check (V8). Defined by the handshake spec (S1, I1); closes when that spec is approved.
- **O-C5 (staking spec, M3):** effective weights must meet W1's cap and n = 3f + 1; if too few seats qualify, the previous committee stays (design, Staking).
- **O-C6 (leader configuration pinned; timeouts tuned in S1).** *Pinned*, as consensus rules that the Quint model assumes (M2a):
  - `RoundRobin` with `Terms::rotating()`: term length 1, so every nullification covers exactly one view; no stall timeout; zero optimistic views (CW `simplex/elector.rs:77-100`);
  - the application answers every handoff request with `Handoff::Wait`, so there is no pipelined handoff (CW `simplex/mod.rs:278-300`).

  The unit test `engine_config_is_pinned` checks this. Changing it needs a spec update, the model's re-scoping and owner approval. *Tuned from T8–T11*, as local settings rather than consensus rules: the leader, certification and retry timeouts, the skip policy and the idle heartbeat.
  - *S1 PR 5c finding (simulation):* the leader waits out the idle heartbeat before it proposes, so the leader timeout must exceed it. The idle runs used a 2 s heartbeat with a 3 s leader timeout and a 3.5 s certification timeout; the loaded runs kept 1 s and 1.5 s. Kept (owner, 2026-12-10).
  - *Leader skip on by default (owner, 2026-12-10):* CW's `SkipPolicy::Enabled` with a 10 s inactivity timeout. With one validator powered off, it kept the healthy bars at n = 7, where turning it off halved the views that fit and doubled the payment p50 (PR 5c).

## Changelog

- 2026-12-08: pin recorded; Patch 4, the carried requirements and the upstream issue drafts added from the signer spec.
- 2026-12-09: first full draft for spike S1 part 1: fork rules (F1–F3), Patch 1 by committee shape and weighted acceptance (W1–W6), Patch 2 (V1–V11), Patch 3 with the stalled-view fetch (L1–L5), Patch 4 as rules R1–R3, the block path (B1–B4), the Quint model (M1–M4), simulation tests T1–T16 and decision 0022.
- 2026-12-09: Quint runs set at 5,000 samples with a 10-minute cap per instance, recorded in M5; the 100,000-sample runs move to the nightly CI job. The model's random-run steering was improved (`byzFollow`, `catchUp`; in `n4_skewed` and `n7_skewed` the Byzantine leader now leads view 2) so that every witness is reached; the two shortcuts do not change the reachable states. The model now also loads in Apalache.
- 2026-12-09: owner decisions O-C1 to O-C3. W3 now states its proof and why each condition is needed. L3 is reduced to one voter call to CW's existing ancestry request: no resolver change, retirement exact, and the resolver's gap stated with code references. The security argument points to W3.
- 2026-12-09: Codex round 1 (approve with fixes; `prompts/reviews/consensus-spec-codex-findings.md`):
  - L3 is bounded to one stalled-view ask per node, through a small resolver change, with tests for the bound over a long period without finalization (T17);
  - L3 recovery is stated as eventual under assumptions A1–A3, and the timing claim is dropped; recovery latency is measured in T11;
  - the "sufficiently behind" case is stated;
  - M2a scopes the Quint model and lists each omitted pinned transition with the test that covers it;
  - W1 admission is separate from the shared `CommitteeVerifier` (V1);
  - W5 separates quorum equivalence from reconstruction sufficiency, and B2 separates possible from guaranteed reconstruction;
  - O-C6 pins the leader configuration;
  - new tests: the cap near u64::MAX, B3 at each finalize release, T11's pass bars, a non-vacuous T12, and T3–T6's L3 recovery checks;
  - the nightly negative control asserts a real violation;
  - every rule's evidence is labelled proof, model check or test.
- 2026-12-09: owner decisions on S1 PR 3 (#18): L3 ignores a `Stalled` at or below the last accepted view, and a new epoch's resolver starts afresh; Patch 3 carries the counter `kestrel_l3_recovered_total{kind}`; the L3-off switch for T3–T6 is test-only. New tests `stalled_view_restarts_with_new_epoch` and `stalled_recovery_counted_once_per_ask`.
- 2026-12-09: Codex round 1 on S1 PR 3 (`prompts/reviews/s1-pr3-patch3-codex-findings.md`): L3 keeps at most one stalled-ask retirement pending in CW's resolver mailbox and opens the replacement fetch only after it applies; the counter counts a reply only while its stalled ask is unsettled; the two upstream tests that waited for routine broadcasts are adapted, not excepted. New tests `stalled_recovery_counts_only_unsettled_asks` and `stalled_retirements_coalesce_under_backpressure`.
- 2026-12-10: Codex review of S1 PR 4 (`prompts/reviews/s1-pr4-patch4-codex-findings.md`): the failure-handling row and the replay security argument are limited to views above the configured replay floor and say the stop comes before live voting, after any earlier replay reports.
- 2026-12-10: S1 PR 5a (simulation harness and safety tests): T13 gains the cases exactly at and below the replay floor (Codex, PR #19); V10's evidence names the simulation through CW's batcher and reporter (Codex, PR #17).
- 2026-12-10: Codex review of S1 PR 5a (`prompts/reviews/s1-pr5a-sim-harness-codex-findings.md`): "Checked in every scenario" names the M3 chain check over every finalization report, the three places own votes are judged, and V4 on reported votes; V10's simulation evidence adds a second valid signature.
- 2026-12-10: Codex round 2 on S1 PR 5a: own votes are judged at the voter's send, which follows its batcher enqueue with no await between.
- 2026-12-10: S1 PR 5b: Patch 5 (H1–H3), the test-only L3 hooks: the L3-off switch and the logs that tie each counted reply to the certificate the voter left its view by. The L3 recovery checks state how each of T3–T6 keeps its node behind, that the reply is matched byte for byte, and the L3-off window; certification is refused by answering `false`. T5, T6 and T17 name their pull-request lengths; T5's B4 and T6's B2 wait for PR 5c; T17 samples the resolver's open fetches (at most one).
- 2026-12-10: Codex review of S1 PR 5b (`prompts/reviews/s1-pr5b-sim-l3-codex-findings.md`) and owner decisions: Patch 5 approved, renamed "test-only simulation hooks" and extended to H1–H5. Its hooks are inert outside `kestrel_test::capture` and its logs capped. H2's ordered trace ties each exit to the reply that caused it, replacing byte matching. H4 counts open stalled asks for T17. H5 adds crash points for T6. The L3-off check reads view transitions from the first stall. T3 states its 2 s grace period and compares nodes one by one; T4 requires the recipients' notarization and finalization over views 5–104; T6 crashes at every point and checks finality while the victim is down; T17 requires a fresh stall every cut.
- 2026-12-10: S1 PR 5c part 1: the coded runs (CW's coding marshal, shard engine and `Marshaled` under Simplex, with dummy payloads of 2.6 KB per payment at 300 payments/s) and T8, T10 and T11 on them at n = 7 and 13. On coded runs B3 is evidenced by `Marshaled`'s durable gate rather than the harness's block store. O-C6 records that the idle heartbeat needs a longer leader timeout. Not run: T10's comparison with unpatched CW broadcasts (one vendored build), and T11's L3 recovery latency (with T5/T6 restart times), which follow with T7. Also measured on request: one validator powered off with CW's leader-skip policy on and off, and upload with every transaction carrying its sender's keys (3,950 bytes against the design's 2,600; keys travel only in an account's first outgoing transaction). Part 2 of S1 adds pacing block and shard traffic below the measured uplink with per-channel quotas, measured on a saturated home link.
- 2026-12-10: S1 PR 5c part 2: T5's B4 and T6's B2 run on the coded stack, and T9. T6's B2 run drops every member's shard relays and whole-block service, which is how honest holders dying before relaying look from the network, and kills the notarized block's leader: the view is nullified and the block never finalized. T9 checks "at most one timeout" as gaps of at most the certification timeout plus 1 s between the other members' finalizations; the 5 Mbps member falls behind under 300 payments/s with or without the flood.
- 2026-12-10: Codex review of S1 PR 5c (`prompts/reviews/s1-pr5c-sim-coded-codex-findings.md`) and owner decisions. Part 1 fixes: B3 is checked at every coded finalize release against the runtime's durable bytes, with a kill-at-release test, replacing the reliance on `Marshaled`'s gate; archive repair is checked apart from B3, waiting up to 120 s for lagging members; reports count missing samples and healthy runs must be complete; upload is reported per validator and channel; T8 gains a TCP-like row; dummy-block checks use `checked_add`, with tests for truncated, oversized and overflowing blocks. Owner decisions: the speed bars apply to healthy runs only; T7 has no simulation-only epoch driver and waits for the node's (M1/M3); leader skip stays on by default; the idle 3 s leader timeout stays under O-C6. Still pending: T10's unpatched control and T11's L3 recovery latency.
- 2026-12-10: Codex review of S1 PR 5c, part 2 fixes. T9 is checked view by view and vote by vote, from a tap on each node's vote channel and reporter: every slow-led view costs at most one timeout, but "votes keep flowing" is missed. At 300 payments/s the 5 Mbps member's shard relays need about 7.6 Mbps of its uplink, and its votes queue behind them, 5–14 s late and later not before the run ends, flood or not; its test is ignored as a known miss until S1 part 2 paces block and shard traffic. Owner: T6's late certification of a nullified view is accepted as allowed by B2. T6's dropped-relay run is now named the availability proxy and is checked after the leader returns: no finalize vote but the leader's own, the block never finalized; certification of the nullified view does complete late at two members once the leader serves the block, which B2 allows ("certification stays pending"). New T6 runs: the control with relays and backfill (rebuilt, finalized) and holder loss within f (leader and one unrelayed holder killed; rebuilt from the five remaining holders, finalized and stored everywhere after the restarts). Holder loss beyond f is not run. T5 targets every block any member finalized before the join and states the overlap; its sync took 8.0 s (the 11.25 s reported before was wrong).
- 2026-12-10: V8 and O-C4 point to the handshake spec's I1, which defines what `ValidatorKey`'s verifier checks once S3's code lands.
- 2026-12-14: Patch 7, at most 16 certification gates (E1; decision 0044), and upstream issue draft 6.
- 2026-12-14 (M1 PR 6d; owner, decision 0047): B4 prunes marshal's finalized archives on the store's schedule.
- 2026-12-14: L3 asks from the first timeout that constructs a nullify in a view, not only from the nullify retry (owner, option 1 of `docs/research/slow-rejoin-findings.md`; decision 0049).
- 2026-12-22 (proposed, decision 0057): Patch 8, a frame limit per channel in `commonware-p2p` (N1), the second vendored crate (F1, F2).
