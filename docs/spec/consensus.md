# Spec: consensus

Status: draft (spike S1, part 1)
Owner approval: pending

## Purpose

Kestrel finalizes blocks with Commonware Simplex. A block is final once validators holding more than two-thirds of the epoch's frozen stake sign it, and no two different blocks are ever finalized at one height while less than one-third of that stake is Byzantine. This spec fixes the four Kestrel patches that make Simplex weigh stake, sign with post-quantum votes, build certificates locally, and stop on a corrupted own-vote journal. It says exactly what changes upstream and what stays as shipped, and why the parts left as shipped are still correct.

## Scope

**Covers:**
- the Commonware pin and how the patched crate is carried (F1–F3);
- the committee rules consensus needs, and the quorum (Patch 1, W1–W6);
- the post-quantum vote and certificate scheme, including the weighted verification wallets rely on (Patch 2, V1–V11);
- local certificate assembly and the stalled-view fetch (Patch 3, L1–L5);
- stopping on conflicting own votes at replay (Patch 4, R1–R3);
- how a block travels from proposal to finalization under weights (B1–B4);
- the Quint model (M1–M5) and the deterministic simulation suite for S1 part 1 (T1–T16);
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
| every other `commonware-*` crate | 2026.11.0 | crates.io, unmodified |

`vendor/commonware-consensus/` is the published crate's source plus the patches in `vendor/commonware-consensus.patches/`, one file per patch, applied in numeric order:

| File | Patch | Upstream files touched |
| --- | --- | --- |
| `0003-local-certificates.patch` | Patch 3 | `simplex/actors/voter/actor.rs`, `simplex/actors/resolver/` |
| `0004-replay-conflicting-own-votes.patch` | Patch 4 | `simplex/actors/voter/round.rs` |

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

### Fork (F)

F1. **Exact source.** The vendored tree equals the published `commonware-consensus` 2026.11.0 crate with the listed patch files applied in order, byte for byte. No other upstream file differs.
- Proved by: CI check `vendor-check` (download the published crate, verify its crates.io checksum, apply the patches, compare trees).

F2. **Upstream behaviour kept.** With Kestrel's patches applied, CW's own `commonware-consensus` test suite passes, except tests that assert a routine certificate broadcast, which Patch 3 removes. Each excepted test is listed in the patch file's header with the reason.
- Proved by: CI job `vendor-upstream-tests`.

F3. **Patch list.** Every diff against CW is listed in this spec with its reason and tests. A new diff needs a spec update and owner approval first.

### Patch 1: stake weighting (W)

W1. **Committee shape.** Consensus accepts an epoch's committee only if all of these hold:
- n = 3f + 1, with 4 ≤ n ≤ 127 (so n is 4, 7, 10, 13, …, 127);
- keys are distinct and strictly ascending, every weight is at least 1, and W fits in a u64;
- the **voting-power cap** holds: 3 × (top-f weight) < W.

Building the scheme for a committee that fails W1 returns an error naming the failed check. A node that reads such a committee from finalized state stops: finalized state that breaks a consensus rule is corruption.
- Proved by: unit tests `committee_rejects_n_not_3f1`, `committee_rejects_cap_violation` (3 × top-f = W and = W + 1), `committee_rejects_zero_weight`, `committee_rejects_duplicate_key`, `committee_rejects_weight_overflow`; vectors `vectors/committee-*.json`.

W2. **Quorum.** Q = ⌊2W/3⌋ + 1, computed in u128. A set of distinct members reaches quorum when its summed weight is at least Q. Q > 2W/3, and W − Q < W/3.
- Proved by: unit test `quorum_formula` (W = 1 … 10,000 against exact rational arithmetic, and W = u64::MAX); vectors `vectors/quorum.json`.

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
- Proved by: Quint lemmas `QuorumIffSeats`, `LightSetsAreSmall`, `HonestShards` (M1); unit test `seats_agree_with_weight` (exhaustive over every committee with n ∈ {4, 7} and weights 1–6, and 100,000 random committees with n ∈ {10, 13, 31, 127} that pass W1).

W4. **Acceptance is weighed.** Every check that accepts a certificate, on validators and in wallets, sums signer weights against Q (V5). No acceptance check counts seats. This holds for every committee record a verifier is handed, including records that break W1, which a wallet's E3 check would still accept.
- Proved by: V5's tests and vectors.

W5. **Count-based sites left as shipped.** These CW sites count seats. Under W1 each makes the same decision as weights (W3), so each stays unchanged:

| Site | What it counts | Why it is correct under W1 |
| --- | --- | --- |
| Batcher quorum for readiness and assembly (CW `actors/batcher/round.rs:93`; `verifier.rs:113-125`, `159`, `181`, `216-220`) | 2f + 1 distinct signers, pending and verified separately | 2f + 1 seats ⇔ weight ≥ Q, so a count quorum always assembles under V6 and the `expect` at `verifier.rs:219` never fires |
| Skip gate (CW `actors/batcher/actor.rs:135-140`, `214-235`) | 2f + 1 recently active seats including itself | the same equivalence |
| Coding threshold (CW `marshal/coding/types.rs:596-611`) | `minimum_shards` = f + 1 | every quorum holds f + 1 honest notarizers (B2) |
| Leader rotation (CW `simplex/elector.rs:312-320`, `410`) | round-robin over seats | rotation may count seats |
| Skip budget (CW `simplex/engine.rs:59-61`) | n terms | a resource limit |
| Encoding bounds (CW `marshal/limits.rs`, `Signers` decoding) | n | resource limits |

CW Simplex has no f + 1 honest-witness threshold: apart from the coding threshold above, the only fault-model calls on Simplex and marshal paths are the two batcher sites above and the stock schemes, which Kestrel does not use (CW `cryptography/src/ed25519/certificate/mod.rs:201`, `222`). Any later threshold that must contain an honest member uses weight W − Q + 1 (> B by W2).
- Proved by: T2 (skewed weights at n = 7 and 13), T3 (f and f + 1 seats cut off), twins T1; review of the list above against `grep -rn 'quorum\|max_faults\|participants().len()'` at CW.

W6. **Weights are frozen per epoch.** A scheme is built once per epoch from that epoch's committee and never changes. A vote or certificate for epoch e is checked only against epoch e's committee (CW `Provider::scoped`).
- Proved by: T7 (epoch boundary with changed weights).

### Patch 2: post-quantum votes (V)

V1. **Scheme.** `kestrel_consensus::scheme::Scheme` implements CW's `certificate::Verifier` and `certificate::Scheme` (CW `cryptography/src/certificate.rs:246-494`) with `Subject` = CW's Simplex subject, `Faults` = `N3f1` (required by CW's Simplex bound, `simplex/scheme/mod.rs:118-140`, and used by no Kestrel acceptance path), `PublicKey` = `ValidatorKey`, `Signature` = `VoteSignature` and `Certificate` as in State and formats. It is attributable (`is_attributable` = true) and not batchable (`is_batchable` = false).
- Proved by: `kestrel-consensus` scheme tests mirroring CW's per-scheme cases in `simplex/types.rs` (round trips, wrong namespace, wrong scheme, insufficient signers, conflicting-vote detection), and the simulation suite, which runs the voter and batcher with this scheme.

V2. **Signing.** `sign(subject)` returns `None` when this node is not a member. Otherwise it signs C4's M with the node's `CompositeSigningKey` of purpose `ValidatorConsensus`, role `vote`, the chain ID, deterministically (crypto spec, decision 0003), and returns the attestation with this node's index. Signing the same subject twice gives identical bytes, as CW requires (CW `simplex/config.rs:158-160`).
- Proved by: unit tests `sign_is_deterministic`, `sign_returns_none_for_non_member`; vectors `vectors/vote-*.json` (one per kind: subject, M, signature).

V3. **Kinds stay apart.** A signature made for one kind never verifies as another kind, another chain, another epoch or another view.
- Proved by: unit test `vote_kind_and_round_separation`; crypto vector `context-separation.json`.

V4. **Attestation verification.** An attestation is valid only if its signer index is below n and its signature verifies, with both halves, under that member's key, C4's M for the subject and ctx(`vote`, chain_id), using the crypto spec's canonical decoding. Anything else is invalid, and CW's batcher blocks the sender as shipped.
- Proved by: unit tests `attestation_rejects_index_out_of_range`, `attestation_rejects_noncanonical_signature` (the crypto spec's non-canonical vectors as vote signatures), `attestation_rejects_other_member_key`.

V5. **Certificate verification (the weighted check).** `verify_certificate` accepts a certificate for a subject only if, in this order, cheapest first:
1. `bit_count` = n;
2. k equals the number of set bits, and k ≥ 1;
3. the summed weight of the set bits is at least Q;
4. every signature verifies under V4 for its signer.

Steps 1–3 run before any signature is checked. `verify_certificates` checks each certificate on its own and returns the same verdict as calling `verify_certificate` on each. The scheme never infers acceptance from the signer count.
- Proved by: unit tests `certificate_accepts_exact_quorum_weight`, `certificate_rejects_weight_q_minus_1`, `certificate_rejects_count_quorum_below_weight` (a committee that breaks W1's cap, with 2f + 1 light signers below Q), `certificate_accepts_weight_quorum_below_count` (2f heavy signers above Q, also breaking the cap), `certificate_rejects_bitmap_length_mismatch`, `certificate_rejects_count_mismatch`, `certificate_rejects_trailing_bits`, `certificate_rejects_one_bad_signature`, `certificate_rejects_other_subject`; vectors `vectors/finalization-reject-weight-*.json` and `finalization-accept-*.json`, which the wallet-trust spec's E2 uses.

V6. **Assembly.** `assemble` builds a certificate from attestations without verifying them (CW's contract, `certificate.rs:473-487`): it rejects an unknown signer or a duplicate signer, sorts by signer index, and returns `InsufficientAttestations` unless the signers' weight is at least Q. `optimistic_assemble` is CW's `verify_then_assemble` (`certificate.rs:501-543`), as for CW's non-batchable Ed25519 scheme. A set of attestations that each pass V4 and reach Q always assembles into a certificate that passes V5.
- Proved by: unit tests `assemble_requires_weight`, `assemble_rejects_duplicate_and_unknown`, `assembled_quorum_verifies` (property test over random W1 committees and signer sets).

V7. **Bounded decoding.** The certificate codec config is n: decoding rejects `bit_count` > n or k > n before allocating, and `max_certificate_size(n)` is the formula above. A vote decodes only as one 2,484-byte signature.
- Proved by: unit test `certificate_decode_bounds`; fuzz target `consensus_certificate_decode`.

V8. **Identity key.** `ValidatorKey` is the participant identity CW's p2p and Simplex use (CW `simplex/config.rs:150-157`). Its CW `Verifier::verify(namespace, msg, sig)` returns false for every input until the S3 handshake spec defines the handshake transcript; no S1 path calls it (the simulated network does not authenticate, and votes are checked by V4).
- Proved by: unit test `identity_verify_fails_closed`.

V9. **No seed and no VRF.** Leader election is CW's `RoundRobin`. The scheme carries no randomness beacon.

V10. **Equivocation is judged by message.** Conflicting votes are defined only by the signer spec's D4 table (adopted below). CW's batcher raises evidence by comparing proposals and only blocks the sender when one subject arrives with different bytes (CW `actors/batcher/round.rs:262-270`, `302-306`, `336-344`); under V2 an honest node never sends one subject twice with different bytes.
- Proved by: signer spec T15; unit test `same_subject_other_bytes_is_not_evidence`.

V11. **Vote IDs.** A vote's ID is crypto spec I1's `message_id(ctx(vote, chain_id), M)`; it never includes signature bytes.
- Proved by: crypto spec test `vote_kind_separation`.

### Patch 3: local certificates (L)

L1. **No routine certificate broadcast.** The voter's broadcast phase no longer sends the notarization, nullification or finalization it built (CW `actors/voter/actor.rs:1013-1039`). It still journals them, reports them to the application and gives them to the resolver, exactly as shipped. Each node assembles its own certificates from votes it verified (Patch 2).
- Proved by: unit test `no_routine_certificate_broadcast` (certificate-channel traffic in a healthy run is zero); T10 bandwidth comparison against unpatched CW.

L2. **Nullify retry keeps its entry certificate.** On a nullify retry the voter still sends the best certificate for entering its current view (CW `actor.rs:999-1007`, `594-615`; `state.rs:576`), unchanged.
- Proved by: CW test suite (F2); T4.

L3. **Stalled-view fetch.** When the voter's `timeout` takes its retry branch for its current view v (CW `actors/voter/actor.rs:593-617`), the voter also calls the resolver's existing ancestry request: `resolver.resolve(v + 1, v, Kind::Nullification, None)` (CW `actors/resolver/ingress.rs:286`). That one call is the whole of L3. The resolver actor, its state, its wire key and the responder are unchanged. Everything below is CW as shipped:
- **The request.** It is keyed by v and sent untargeted, to any peer (`resolver/actor.rs:303-341`). The resolver engine deduplicates by key, as CW's background rescans already rely on, so further retries in v add no request.
- **The answer.** Peers reply with `produce(v)` (`resolver/state.rs:325-348`): a finalization at or above v, else the certified notarization of v, else a nullification covering v, else their certified floor if v is at or below it.
- **Delivery.** The reply is verified (`validate`, `resolver/actor.rs:343`, with V5) and handed to the voter as a recovered certificate (`resolver/actor.rs:469`). The voter admits a certificate from any retained view, including views ahead of its own, and enters the next view (`voter/actor.rs:899-929`). A floor above v also raises the resolver's highest seen view, so CW's background scan then fetches any nullifications still missing below it (`resolver/state.rs:376-395`).
- **Retirement.** A covering nullification of v settles the ask, and any finalization at or above v retires it (`Ask::ancestry`, `Until::Finalization`; CW `actors/mod.rs:16-79`, `resolver/state.rs:285-303`). If the node instead left v on a notarization, the ask stays open: it is retried at CW's `fetch_retry_delay` until the next finalization, at one certificate from one peer per retry. At most one ask is open for each view the node timed out in, and each one closes at the first finalization at or above its view.
- **What the shipped resolver lacks.** CW's resolver serves the right certificate for any view, but nothing in CW ever asks it for the node's current view or a later one:
  1. The background scan requests only views below the highest view the resolver has seen in a certificate (`resolver/state.rs:382`, `anchor < self.current_view`). That view rises only with certificates the node already holds.
  2. Ancestry requests are made only for a proposal or certification candidate the node holds (`voter/actor.rs:470-481`, `1246-1250`), and always for a view below it. A node stalled in v holds nothing above v: votes and proposals beyond the admission window are dropped (`simplex/mod.rs:753-766`, `voter/actor.rs:887-897`), and forwarding (`ForwardPolicy`) sends blocks, never certificates.
  3. In stock CW, the way out is the certificate broadcast (`voter/actor.rs:1013-1039`), which L1 removes. The entry certificate on the nullify retry (L2) helps only when the nodes holding the certificate are stalled and retrying too. It does not help when the nodes ahead hold a quorum and keep finalizing, because they never time out.

  Case 3 is the ordinary one: a validator restarting after a crash, reconnecting after a partition, or joining late finds the others ahead and finalizing without it. Without L3, it never re-enters.
- Proved by:
  - unit tests:
    - `stalled_view_requests_current_view`: a nullify retry in v issues exactly one ancestry request for v, and a second retry adds none;
    - `stalled_fetch_settles_on_nullification`;
    - `stalled_fetch_retires_on_finalization`;
  - simulations T6 (kill -9 and restart while the others finalize), T3 (reconnect) and T5 (late join). Each also runs with L3 disabled and must then fail to re-enter;
  - T4 (split by selective Byzantine delivery).

L4. **Missing certificates are fetched.** Every certificate a node needs and lacks (a proposal's parent, a nullification gap, its current view under L3) is fetched through CW's resolver; no other path exists.
- Proved by: T4, T3, T5.

L5. **Boundary evidence.** Each epoch's last finalization is kept (wallet-trust spec RT3). Patch 3 does not change what is stored, only what is broadcast.
- Proved by: T7.

### Patch 4: stop on conflicting own votes at replay (R)

- **Where:** `Round::replay` in `consensus/src/simplex/actors/voter/round.rs:806-845`.
- **Why:** the voter never journals two own notarizes, or two own finalizes, with different proposals for one view. Such a pair is corruption, and the hard rule says corruption stops the node. As pinned, replay ignores a second notarize proposal with a warning (`slot.rs:105-118`) and does not compare finalizes (`round.rs:833-845`). Decision 0010.

R1. The round keeps the proposal of the first replayed own notarize and of the first replayed own finalize. A later replayed own notarize or finalize for that round with a different proposal panics, which stops the node (`catch_panics` false). The same proposal replayed twice is allowed.

R2. Certificates are not compared with own votes, so a replayed certificate for another proposal is not a conflict.

R3. **Scope:** the rounds replay restores. Artifacts at or below the replay floor are skipped before `replay` (`actor.rs:1129-1131`). Those views are finalized and never signed again.

- Proved by: `replay_conflicting_own_notarize_panics` and `replay_conflicting_own_finalize_panics`, each pair in both orders; `replay_same_own_vote_twice_ok`; `replay_own_notarize_with_other_certificate_ok`; T13.
- **Upstream:** issue draft 3 below. Kestrel drops the patch when upstream merges an equivalent check.

### Block path under weights (B)

B1. **Notarize.** A member votes notarize only after CW's coded checks: the commitment's context matches, and its own assigned shard is valid, after which it relays that shard to all (CW `marshal/coding/marshaled.rs:18-30`). Kestrel keeps this as shipped.

B2. **Reconstruction.** Every notarization's signers include at least f + 1 honest members (W3), each of which validated and relayed a distinct shard, and `minimum_shards` = f + 1 (CW `marshal/coding/types.rs:596-611`). So every notarized block can be rebuilt from honest shards while those members stay online. A notarization whose block cannot be rebuilt (all those holders crash before relaying, or a leader encoded an invalid block) leaves certification pending; the view times out and is nullified, as CW documents (`marshaled.rs:67-79`). That costs liveness for one view, never safety.

B3. **Finalize.** A member votes finalize only after certification succeeds, and Kestrel's certification returns success only when the complete block has been reconstructed, executed, validated and written durably (root `CLAUDE.md`; the application side is the node spec's). So a finalization's signers include more than W/3 of honest weight (Q − B > W/3) holding the whole block on disk.
- Proved by: T6 (kill -9 mid-block; after restart every finalized block is readable from more than one-third of honest weight); the sim application asserts that certify is called only after its block is stored.

B4. **Retention and repair.** Missing blocks and certificates are fetched through CW's marshal resolver as shipped. Pruning keeps what the wallet-trust spec's RT3 lists.
- Proved by: T7.

### Quint model (M)

The model is `crates/consensus/quint/weighted_simplex.qnt`; how to run it is in `crates/consensus/quint/README.md`.

M1. **Committee lemmas.** For every instance, over every subset of members: two quorums share more than W/3 (`QuorumIntersection`); honest weight reaches Q when 3B < W (`HonestQuorum`); and, when W1 holds, W3's three statements (`QuorumIffSeats`, `LightSetsAreSmall`, `HonestShards`).

M2. **Protocol.** Members vote notarize, nullify and finalize as Simplex does (one notarize per view, only for a valid proposal: a notarized parent and nullifications for every skipped view; no nullify after finalize; finalize only a locally notarized proposal of a view not nullified). Certificates exist only as sets of votes a node holds whose signers weigh at least Q: no certificate is ever broadcast (Patch 3). Byzantine members sign anything; Byzantine leaders propose anything; the network delivers any vote to any subset of honest nodes, in any order, or never.

M3. **Safety.** Over everything ever signed: at most one notarized proposal per view (`UniqueNotarization`); no view both finalized and nullified (`NoFinalizeAndNullify`); every finalized proposal is notarized (`FinalizedIsNotarized`); every later notarized proposal descends through the finalized view (`NoSkipOfFinalized`). Together these give agreement on the finalized chain.

M4. **Checks and controls.** Instances: n = 4 equal weights; n = 4 and n = 7 skewed under the cap with the heaviest members Byzantine; n = 5 with the cap broken (safety must hold, M1's cap lemmas do not apply); and a negative control with half the weight Byzantine, where the simulator must find a violation. Witness counts show the runs reach finalizations, finalizations over nullified views, honest votes split between two proposals and Byzantine equivocation.

M5. **Runs.** Spec-stage runs use 5,000 samples per instance, seed 0x5151, with a 10-minute cap each. Every instance must finish no violation (the negative control must find one), and every witness must be observed at least once. The nightly CI job (`quint-model`) repeats them at 100,000 samples, with seed 0x5151 + the run number, and enforces the same conditions. Recorded 2026-12-09 (Quint 0.35.0, Rust backend, one core per run):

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
| Committee breaks W1 at scheme construction | Error naming the check; a committee from finalized state that breaks W1 stops the node |
| Vote with a bad signature, an unknown signer or non-canonical bytes | Invalid (V4); CW's batcher blocks the sender |
| Certificate below Q, malformed, or oversized | Rejected before any signature check (V5, V7); the sender is blocked as CW does for invalid certificates |
| A count quorum of verified votes fails to assemble | Cannot happen under W1 (W3, V6); if it did, CW's `expect` at `verifier.rs:219` panics and the node stops, which is the corruption rule |
| Two different own notarizes or finalizes for one view in the journal | Panic at replay; the node stops (Patch 4) |
| Node stuck in a view while peers moved on | L3 fetch on each nullify retry |
| Notarized block cannot be rebuilt | Certification stays pending, the view is nullified, the chain moves on (B2) |
| Crash mid-block | CW's journal replay; votes are durable before release (signer spec) |
| More than one-third of weight offline | The chain pauses without forking and resumes when enough return (T3) |
| Flood on a leader's link | Votes are sent with priority (CW `actor.rs:388`); a flooded leader costs at most its own views (T9) |

## Security argument

**Assumptions.** 3B < W for each epoch's committee; the crypto spec's composite is unforgeable when both halves verify; each validator's journal keeps what it reports as synced (signer spec); eventual synchrony for liveness only.

**Quorum intersection (W2, M1).** Two quorums S₁, S₂ satisfy w(S₁ ∩ S₂) ≥ 2Q − W > 4W/3 − W = W/3 > B, so they share an honest member. Honest weight is W − B > 2W/3, so W − B ≥ Q, and honest members alone can form every certificate. These hold for every committee, with or without the cap, and only weight-based acceptance (W4, V5) is used for them.

**Seats agree with weight under W1 (W3).** Proved in rule W3. So every seat-counted threshold CW ships decides exactly as the weight rule would, and CW's batcher, skip gate and coding threshold stay correct without a patch. The cap is the staking design's own rule ("the top f validators together must hold less than one-third", n ≥ 3f + 1); W1 adds that n = 3f + 1 exactly, which the design's launch sizes (4, 7, 10, 13) already meet.

**Safety (M3).** Simplex's safety argument applies with weights in place of counts: an honest member notarizes one proposal per view and never finalizes a view it nullified; by intersection, two notarizations of one view, or a finalization and a nullification of one view, would need an honest member to vote twice. A proposal that skips a view needs a nullification of that view, which cannot coexist with its finalization. Local assembly (Patch 3) changes only who holds a certificate, never which certificates can exist, because every certificate is checked by V5. The Quint model checks this with arbitrary delivery and Byzantine signers.

**Liveness with local certificates (L3).** After synchrony, every honest vote reaches every honest node within Δ. If some honest node holds a certificate that lets it leave view v, a node stuck in v fetches it on its next nullify retry, so it leaves v within the leader timeout, one retry interval and one round trip. If no honest node holds one, all honest nodes are in v or below and fetch each other's floors the same way; once all are in v, their own votes form a notarization or a nullification locally (honest weight ≥ Q). This is CW's view-synchronization argument with certificate delivery bounded by the retry interval instead of Δ.

**Finalized blocks are stored (B3).** A finalization's honest signers weigh more than Q − B > W/3, and each stored the whole block before signing.

**Replay (Patch 4).** A journal with two different own votes of one kind for one view is corrupt; stopping keeps the node from acting on either.

## Test plan

Unit tests and vectors live in `kestrel-consensus` next to the code. Simulation scenarios live in `sim/` and run on CW's deterministic runtime and simulated network (`commonware-p2p` `simulated`, CW `p2p/src/simulated/ingress.rs:173-305`), each reproducible from its seed. CW's twins harness comes from the `mocks` feature (CW `simplex/mocks/twins.rs`).

**Checked in every scenario:** no two different blocks finalized at one height; no honest node releases two votes that conflict under D4; no honest node stops except where the scenario expects it; every certificate any node accepts passes V5 against the epoch's committee.

**Link profile "home":** 7 or 13 validators split across North America and Europe; one-way latency 20–40 ms within a region and 45–60 ms across the Atlantic, jitter (standard deviation) 10 ms, 50 Mbps up and 300 Mbps down per validator. Fault scenarios add to it.

| Test | Scenario | Pass | Rules |
| --- | --- | --- | --- |
| T1 Twins | CW's twins campaigns against the Kestrel scheme, n = 4 (f = 1) and n = 7 (f = 2), equal and skewed weights under the cap | No safety violation in any scenario; liveness resumes after the scripted prefix | W3, W5, V5, M3 |
| T2 Skewed stakes | n = 7 weights [4, 4, 4, 4, 3, 3, 3] and n = 13 weights [13, 13, 13, 10 × 12] (both under the cap: 24 < 25 and 153 < 159); the heaviest f members offline, then the lightest f | Progress in both; finalizations carry signer sets of weight ≥ Q | W3, W5, V5 |
| T3 One-third cut off | Partition the f heaviest members (just under one-third) for 60 s, reconnect; then partition f + 1 members (over one-third) for 60 s, reconnect | f: progress continues. f + 1: no finalization during the cut, no fork, progress resumes within 10 s of reconnecting | L3, L4, W2 |
| T4 Selective delivery | A Byzantine member sends its notarize for view v only to some honest nodes, so only they assemble the notarization, and then votes with them so they keep finalizing without the rest; repeated over 100 views | Every honest node leaves every such view and votes again; with L3 disabled, the nodes left behind on the same seed never re-enter | L1–L4 |
| T5 Late join | One member starts 5 minutes after the rest | It catches up through L3 and marshal, and votes within 30 s of starting | L3, B4 |
| T6 Kill -9 mid-block | Crash a random member at random points (including during journal and block-store syncs) every 10–60 s for 30 minutes, restarting it from its storage | No safety violation; each restart votes again within 10 s, while the others keep finalizing without it; every finalized block is held on disk by honest members over W/3. With L3 disabled, a restarted member never votes again | B3, L3, signer spec J1 |
| T7 Epoch boundary | Three epochs with changed weights and one changed key; prune the old epoch's partitions after the boundary | Votes for epoch e check only against e's committee; the boundary finalization is kept; pruning loses nothing later needed | W6, L5, B4 |
| T8 Loss and jitter | Home profile with 5% message drop and 100–200 ms jitter on every link | No safety violation; progress continues; report finality | L3, L4 |
| T9 Flooded leader | Limit one member's links to 5 Mbps and flood its download with junk from a Byzantine member during its views | The chain continues; that leader's views cost at most one timeout each; votes keep flowing (priority) | L3 |
| T10 Bandwidth | Healthy home profile, 7 and 13 validators, idle (empty block every 2 s) and loaded (blocks every 250 ms at 300 payments/s); same seeds with unpatched CW broadcasts | Report bytes sent per validator per second by channel; certificate-channel bytes are zero in healthy runs | L1 |
| T11 Finality | Same runs as T10 | Report block finality p50, p95, p99 (proposal to local finalization at each validator) | design targets |
| T12 Signer rollback | Restore one member's voter journal to a non-empty earlier snapshot in the same epoch and restart it without the wizard (signer spec AR3) | The chain stays safe with that member counted as Byzantine; any conflicting vote it sends is reported as D4 evidence by peers | signer spec AR3, D4 |
| T13 Conflicting own-vote replay | Write two different own notarizes (then finalizes) for a view above the replay floor into a member's journal, both orders | That member stops at replay; the rest continue | R1–R3 |
| T14 Weighted acceptance | Feed every member certificates of weight Q − 1, wrong bitmap length, extra signatures, and one bad signature | Every one rejected before voting on it | V5, V7 |
| T15 Model | Quint lemmas and safety runs (M1–M5) | M5's conditions, each night in CI | M1–M5 |
| T16 Upstream suite | CW's consensus tests on the vendored crate | Pass except the listed broadcast tests | F2 |

Fuzz targets: `consensus_certificate_decode`, `consensus_vote_decode` (nightly).

## Measurements (S1 part 1)

Simulated numbers come from T10 and T11 and are recorded in the pull request and in `docs/STATUS.md`, never in git as logs. Estimates for scale: each validator sends two votes per block to n − 1 peers, about 2 × 2.6 KB × (n − 1): about 31 KB per block at 7 and 62 KB at 13, so about 1 and 2 Mbps of votes at four blocks a second, before block shards.

## S1 part 2 (real home PCs, not started)

Run later, on the owner's machines and people: 7 then 13 validators on Linux and on Windows under WSL2 across North America and Europe, with the same faults as T3, T6, T8 and T9, plus wallet restore and vote priority on a saturated home uplink. Its pass bars are the design's (p50 block finality ≤ 0.35 s, p99 ≤ 1 s, payment p50 ≤ 0.5 s, upload ≤ 25 Mbps at 300 payments/s). It needs its own runbook.

## Upstream issue drafts (Commonware)

### 1. Journal recovery (closes Kestrel open finding F1)

**Title:** segmented journal recovery cannot tell a torn in-flight write from loss of synced data

**Body:**

At `v2026.11.0` (`2a4fd93`), `journal::segmented::variable` recovery treats any page checksum failure as a torn write. It truncates the section at the first invalid page, even when later pages in the section are valid, and recovery succeeds with only a `warn!` (`storage/src/journal/segmented/variable.rs:405-407`, `660-737`). The test `test_segmented_variable_replay_repairs_torn_interior_page_when_reached` (`variable.rs:2311-2370`) shows this: it syncs 15 items, corrupts interior page 1, and replay returns items 0–6, truncates, and `finish()` returns Ok.

The checksum failure is detected, but recovery cannot distinguish it from a torn in-flight write. The paged-blob test helper documents that "a crash during an in-flight fsync can lose an interior page while later pages persist" (`runtime/src/utils/buffer/paged/mod.rs:150-152`). So recovery also silently drops items that were durable before the last sync, for example after bit rot or a filesystem error.

For the Simplex voter this matters, because each section is a view and synced items include the node's own votes (`consensus/src/simplex/actors/voter/actor.rs:313-362`). If a synced vote is truncated and the view is still active after restart, the node can sign a conflicting vote. The voter cannot see that a repair happened.

A simple tail-only rule does not work. The voter writes sections other than the newest, for example certification results for earlier views (`actor.rs:646-666`), so a crash can legitimately tear a non-newest section.

**Possible directions:**
1. Record a durable synced length per section, so recovery can refuse to truncate below it.
2. Have `Recovery` report which sections it repaired, so the voter can refuse more than one. Each voter iteration writes at most one section before syncing (`actor.rs:331-334`).
3. Document the gap as a property of the journal.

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

## Open questions

- **O-C1 (decided 2026-12-09):** approved by the owner. Committees are n = 3f + 1, with the f heaviest holding less than one-third of the stake, and CW's batcher stays unpatched (W1, W3 with its proof, decision 0022).
- **O-C2 (decided 2026-12-09):** the owner asked whether CW's resolver already lets a stalled node fetch what it needs once Patch 3 is in place, with L3 to be dropped if so and kept minimal if not. It does not: CW never requests the current view (L3, "What the shipped resolver lacks"). L3 is kept as one voter call to the existing ancestry request, with no resolver change.
- **O-C3 (decided 2026-12-09):** approved by the owner. The fork is a vendored `commonware-consensus`, with one patch file per patch (F1, decision 0022). It changes the root `Cargo.toml` and adds `vendor/`.
- **O-C4 (S3):** the handshake transcript that `ValidatorKey`'s `Verifier` will check (V8).
- **O-C5 (staking spec, M3):** effective weights must meet W1's cap and n = 3f + 1; if too few seats qualify, the previous committee stays (design, Staking).
- **O-C6 (S1 tuning):** engine timeouts (leader, certification, retry, skip), the idle heartbeat and the stable-leader option, set from T8–T11. They are local settings, not consensus rules.

## Changelog

- 2026-12-08: pin recorded; Patch 4, the carried requirements and the upstream issue drafts added from the signer spec.
- 2026-12-09: first full draft for spike S1 part 1: fork rules (F1–F3), Patch 1 by committee shape and weighted acceptance (W1–W6), Patch 2 (V1–V11), Patch 3 with the stalled-view fetch (L1–L5), Patch 4 as rules R1–R3, the block path (B1–B4), the Quint model (M1–M4), simulation tests T1–T16 and decision 0022.
- 2026-12-09: Quint runs set at 5,000 samples with a 10-minute cap per instance, recorded in M5; the 100,000-sample runs move to the nightly CI job. The model's random-run steering was improved (`byzFollow`, `catchUp`; in `n4_skewed` and `n7_skewed` the Byzantine leader now leads view 2) so that every witness is reached; the two shortcuts do not change the reachable states. The model now also loads in Apalache.
- 2026-12-09: owner decisions O-C1 to O-C3. W3 now states its proof and why each condition is needed. L3 is reduced to one voter call to CW's existing ancestry request: no resolver change, retirement exact, and the resolver's gap stated with code references. The security argument points to W3.
