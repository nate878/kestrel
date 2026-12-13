# M1 PR 2e: Codex findings

Safety code: 3 rounds at most. Prompts: `m1-pr2e-codex-r1.md` and later rounds.

## Round 1

Prompt: `m1-pr2e-codex-r1.md`, at commit 9168c9e. Output, verbatim:

**Verdict: approve with fixes.** The genesis commitment matches the protocol and pinned Commonware. The full vector needs to tie its first child to that commitment and make two rejection cases more precise.

At `2a4fd93`, `Floor::Genesis` takes the view-zero payload, and Commonware’s coded harness builds it with the genesis digest twice, `hash_context` over the codec-written Simplex context, and 1+1 coding. W1 requires distinct keys in strictly ascending byte order, so member zero is unambiguous. The sim still uses that same key, context, and `PayBlock::new` inputs, preserving both its genesis block and commitment. The protocol’s Block section and consensus README agree with the implementation. [Commonware floor](vendor/commonware-consensus/src/simplex/config.rs:97) · [Coded harness](vendor/commonware-consensus/src/marshal/mocks/harness.rs:2903) · [Context hash](vendor/commonware-consensus/src/marshal/coding/types.rs:442) · [W1 admission](crates/consensus/src/committee.rs:97) · [Sim wiring](sim/src/coded/node.rs:49)

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [genesis_vector_tests.rs:132](crates/execution/src/store/genesis_vector_tests.rs:132) | The stored child certifies in execution but carries the wrong coded parent commitment. | Its context uses `0xa1…` and `0xa2…` for the parent root and context hash. Execution checks only the parent block digest. [Commonware compares the full commitment](vendor/commonware-consensus/src/marshal/coding/validation.rs:91). | Build the child with the derived genesis commitment and assert exact equality after decoding its context. |
| Medium | [genesis_vector_tests.rs:100](crates/execution/src/store/genesis_vector_tests.rs:100) | The missing-payout fixture fails at the account count. | The decoder consumes account bytes to fill the fixed payout field, then reports `AccountCount(605951382)`. [Genesis decoder](crates/protocol/src/genesis.rs:136) | Cut the body inside the payout field and assert `Truncated` at that offset. |
| Low | [genesis_vector_tests.rs:197](crates/execution/src/store/genesis_vector_tests.rs:197) | The genesis transaction fixture covers only the stale-root case. | It appends a transfer to the genuine header and gets `TxRoot`. The test checks only the error string. | Assert the fixture has the actual genesis header and one transfer. Also recompute its transaction root and assert certification rejects the resulting foreign height-zero block. |

I independently recomputed the fixture’s chain ID, genesis header digest, and coding commitment. The other six body rejections match their named checks. Hedged signing is the only randomness found during regeneration. It also changes the child’s transaction root and digest and the negative block’s bytes. P5 and STATUS overstate coverage until the fixture fixes land. **Unverified:** Rust test execution and Clippy. The read-only workspace prevented Cargo from building.

**Missing tests**

- Assert the stored first child’s full parent commitment equals the derived genesis commitment before certification.
- Assert `Store::create` rejects a body truncated inside the payout field at that field’s offset.
- Assert certification rejects a height-zero block containing a transfer even when its transaction root matches.

## Round 1 responses

No High.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Medium | The first child names genesis with a stand-in coded commitment | **Yes.** The test helper's context used `0xa1…`/`0xa2…` for the parent's root and context hash; execution's BV1 checks only the parent digest, CW's coded marshal the whole commitment. | The child is built under the real context (`first_context`: view 1, its leader, and genesis's coding commitment as parent; `child_in`, split from `child_at`, takes context bytes). The test decodes the stored child's context and asserts its parent equals the derived commitment, and its bytes equal `first_context`'s. Failed against the old vector; the vector is regenerated. | None. |
| 2 | Medium | The missing-payout case fails at the account count | **Yes.** | `payouts-cut-short`: the small body cut 16 bytes into the payouts, refused as `Truncated { at: 5476 }`, the payouts' offset. | None. |
| 3 | Low | The genesis-with-a-transaction case covers only a stale root | **Yes.** | The test asserts the stored block is genesis's header with one transfer. A second case recomputes the header's `tx_root`: another height-0 block, refused as `ForeignBranch`. | None. |

**Missing tests:** all three added as above.

## Round 2

Prompt: `m1-pr2e-codex-r2.md`, at commit 66f4a59. Output, verbatim:

**Verdict: approve with fixes.** The genesis commitment matches the protocol and Commonware `2a4fd93`. It uses the genesis digest twice, SHA-256 over Commonware’s encoding of the fixed Simplex context, and 1+1 coding. W1 requires strictly ascending keys, so the first member is uniquely the lowest key. The sim supplies the same key and block constructor inputs, preserving its genesis block and `Floor::Genesis` payload. [Commonware harness](vendor/commonware-consensus/src/marshal/mocks/harness.rs:2903) · [Sim wiring](sim/src/coded/node.rs:49)

All three round 1 fixes check out. The stored child carries the scheduled view-1 leader and the full genesis commitment at parent view 0. The payout fixture ends 16 bytes into the payout field, so decoding reports truncation at offset 5476. The two height-zero fixtures cover both forms of the P5 violation: the original header rejects the body with `TxRoot`, and recomputing the root produces a different header that certification rejects with `ForeignBranch`. [Vector test](crates/execution/src/store/genesis_vector_tests.rs:218) · [Certification](crates/execution/src/store/commit.rs:96)

I independently recomputed the chain ID, genesis header digest, coding commitment, child context hash, transaction ID, and transaction roots from the stored bytes. Hedged signing is the only randomness I found. The protocol’s Block section, consensus README, and STATUS agree with the implementation.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Low | [genesis_vector_tests.rs:116](crates/execution/src/store/genesis_vector_tests.rs:116) | The P5 committee fixture leaves W1’s additional admission checks unexercised by the full vector. | Swapped members fail E3 ordering before W1’s shape and stake-cap checks. The existing `genesis_committee_must_pass_w1` test already supplies a five-member record that reaches the shape check. | Reuse the five-member fixture in the vector and expect `NotThreeFPlusOne`. |
| Low | [execution README:103](crates/execution/README.md:103) | The execution vector inventory omits the new fixture. | Its regeneration command selects `regenerate_vectors`, while this fixture uses `regenerate_vector`. | List the fixture and its specific regeneration command. |

**Missing tests**

- A full-vector `Store::create` rejection for an E3-valid committee that fails W1 admission.

**Unverified:** Rust test execution, including signature verification and state-root certification, and Clippy. Cargo could not create its build directory in the read-only checkout. `cargo fmt --all --check` passed.

## Round 2 responses

No High and no Medium: no further round.

| # | Severity | Finding | Verified | Response | Rules added / removed |
| --- | --- | --- | --- | --- | --- |
| 1 | Low | The swapped committee stops at ordering, before W1's shape check | **Yes.** | A second committee case, `committee-not-3f-plus-1`, uses the five-member test record, refused as `NotThreeFPlusOne { n: 5 }`; the swapped one is renamed `committee-keys-not-ascending`. The vector is regenerated. | None. |
| 2 | Low | The README's vector list omits the new vector | **Yes.** | Listed, with its own regeneration command. | None. |

