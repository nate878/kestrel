# Codex findings: M1 PR 2a, account records, genesis state and header (#58)

Each round verbatim, then the responses.

## Round 1 (commit 9a5eeb1), verbatim

**Verdict — Reject (round 1).** `Store::create` can commit genesis state that A1 considers corrupt, and the D-3 guard can miss a resolved `test-utils` feature.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [genesis.rs:62](/home/nate/kestrel-wt/review/crates/execution/src/genesis.rs:62), execution A1 | Balance leaves and key records share the same 32-byte key space. A canonical genesis can commit corrupt state. | P5 permits a keyless account or payout whose address bytes equal a keyed account’s derived record key. The account loop overwrites one value, or the payout loop skips its required leaf. QMDB receives one value for that key. This requires no SHA-256 collision. | Get owner approval for disjoint state keys for the two record kinds. An overwrite check alone would still leave aliasing on reads. |
| High | [recover.rs:95](/home/nate/kestrel-wt/review/crates/execution/src/store/recover.rs:95), [protocol genesis.rs:227](/home/nate/kestrel-wt/review/crates/protocol/src/genesis.rs:227) | `Store::create` accepts a publicly constructible `Genesis` whose body has never passed P5. | `members()` ignores the record version, epoch, activation height and declared count. `create` also skips payout count, account cap, order, balance sum, key binding and epoch length. Oversized fields drive allocations before the storage size check. An oversized change set reaches `Fresh::open`, where pinned Commonware appends and syncs the initial QMDB commit, before refusal. | Require a protocol-validated body at `create` and bound and validate the record head and exact member length before collecting. Reuse the decoder’s checks. |
| Medium | [ci.yml:100](/home/nate/kestrel-wt/review/.github/workflows/ci.yml:100), D-3 | The guard greps feature edges and can miss a feature Cargo actually resolves. | On Rust 1.100.1, explicitly enabling `kestrel-execution/test-utils` for `kestrel-node` printed `[test-utils]` in the resolved feature list, while the job’s grep returned 1. Both default per-package graphs and today’s normal/build workspace graph were clean. The isolated check cannot cover feature unification in a separate combined build. | Match the exact `test-utils` token in Cargo’s `{f}` output for `kestrel-execution`, using the same package selection, features and target as the release build. Keep D-3’s per-package release commands. |

The record codecs match the specified bytes. `malformed_record_is_corruption` covers every `RecordError`, and only an absent pair returns `None`. The bounded byte decoder and fixed-width record readers showed no input-dependent panic path in source review. Member suite and key checks precede W1, which enforces order, distinctness, weights, committee shape and the cap. Those refusals precede storage initialization. The header fields match the specs, including the empty BMT roots and zero-leaf MMR root verified against Commonware `2a4fd93`. The protocol dependency tree passes P6.

**Missing tests**

- `balance_leaf_roundtrip` proves the exact leaf bytes. Compare the full key-record bytes independently too.
- `genesis_state` covers nonce, keys and payout overlap. Add the state-key alias regression and a maximum-size decoded genesis.
- `genesis_header_fields` checks every field. Pin the empty BMT root independently of the helpers used by production.
- `genesis_committee_must_pass_w1` covers shape and suite. Add `MemberKey` and `Record` cases, and assert zero storage writes directly. A successful retry can also follow initialization of an empty store.
- `record_members_and_hash` covers order, hashing and partial truncation. Add a wrong declared count and a whole missing member.
- Exercise the CI guard with `test-utils` enabled and require it to fail.

**Anything to simplify**

- Keep the two entry points and 2d’s planned feature gate. Pass the already staged QMDB batch into the shared commit path so `create` merkleizes genesis once.

`cargo fmt --all --check` and `git diff --check` passed. Test execution and Clippy are **unverified** because the read-only sandbox prevented Cargo from creating its build directory.
## Round 1 responses

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | High | Balance leaves and key records share one 32-byte key space | **Confirmed, and wider than genesis.** Any funded account could send to `H("KESTREL-KEYS", victim)` and halt the chain. Owner decision (2026-12-12): every state key is `H(unique tag, …)`, one tag per record kind, no raw keys (execution A2, decision 0035). It lands as its own PR, #59, and 2a is stacked on it. `leaf_key` is now `H("KESTREL-BALANCE", account hash)`. New test `every_state_key_is_tagged` covers the alias as an account and as a payout, and fails under the old raw key. |
| 2 | High | `Store::create` accepts a hand-built `Genesis` that never passed P5 | **Applied.** `Store::create` takes the body's bytes and runs `Genesis::decode` (P5's body checks, P2's bounds) before W1 and before any storage. `Genesis::members()` rechecks the record head and that the declared count fills it exactly. A decoded genesis has at most 1,151 changes, and `largest_genesis_creates` shows P2's largest genesis fits the WAL entry. |
| 3 | Medium | The CI guard can miss a resolved `test-utils` | **Applied.** The guard reads Cargo's resolved feature list for kestrel-execution (`cargo tree -e normal,build --format '{p} [{f}]'`), for the same packages as the release build. Run locally, it fails both with `--features kestrel-execution/test-utils` and with the feature in `kestrel-node`'s normal dependency, and passes on the branch. |

Missing tests, applied:
- `balance_leaf_roundtrip` compares the full key-record bytes and checks both tagged keys.
- `genesis_header_fields` pins both empty BMT roots and the zero-leaf history root to their published vectors.
- `genesis_committee_must_pass_w1` adds `MemberKey` and `Body` cases. It checks that Commonware's deterministic auditor records no event across each refusal, and that it does record one for a successful create.
- `record_members_and_hash` adds a whole missing member, an extra member, a declared count one too high, a count below 4 and a wrong record version.
- `every_state_key_is_tagged` and `largest_genesis_creates` (above).

Simplify, declined: merkleizing the genesis once. `create` stages the genesis to build its header, and the shared commit path stages it again. That happens once per chain, on at most 1,151 changes. In exchange, every genesis block, executed here or elsewhere, goes through one commit path with the same checks.

Rules added: execution A2 (in #59). Rules removed: none. Finding 2 reuses the decoder's checks rather than adding new ones.
