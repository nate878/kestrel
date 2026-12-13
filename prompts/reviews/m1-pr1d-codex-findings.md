# Codex findings: M1 PR 1d, the genesis body and chain ID (#56)

Each round verbatim, then the responses.

## Round 1 (commit c3a2ddf), verbatim

**Verdict: approve with fixes.** The genesis wire layout and body checks match the scope approved in D-2. The account-count guard runs before any heap allocation, committee and account sizes bound the decoder’s work, and the balance sum uses `checked_add`.

I independently checked both published bodies, replayed all 17 rejection edits in order, and reproduced the published `chain_id`. The cached Commonware source identifies commit `2a4fd93` and confirms that `Sha256::hash` hashes the tag and exact body bytes by concatenation. The A1 helper uses the same address-hash preimage as the previous `wallet_account`.

The W1 split is safe in this diff. No production caller consumes `Genesis::decode`, and `Scheme::new` requires an `AdmittedCommittee`. PR 2’s admission before genesis state is trusted is **unverified**.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [genesis_tests.rs:251](/home/nate/kestrel-wt/review/crates/protocol/src/genesis_tests.rs:251) | No rejection case isolates invalid composite keys. | The keyed cases exercise flag, suite, and A1 mismatch. An implementation that merely hashes the raw key bytes would still pass those cases. | Publish a case with a small-order Ed25519 half and an address recomputed from the malformed key bytes. Use a single keyed account to avoid an ordering failure and assert `KeyInvalid`. |
| Low | [tx.rs:139](/home/nate/kestrel-wt/review/crates/protocol/src/tx.rs:139) | Sharing the keys reader changes an existing public error. | A transaction cut immediately after a complete unsupported key suite returned `KeySuite` before this diff and now returns `Truncated`. Both versions reject it. | Keep suite validation at the call sites before invoking the shared key-payload reader. |
| Low | [nightly.yml:47](/home/nate/kestrel-wt/review/.github/workflows/nightly.yml:47) | The nightly fuzz length cap excludes large valid genesis bodies. | The harness correctly checks byte-for-byte re-encoding of accepted inputs. CI caps genesis at 16,456 bytes, below the 29,356-byte published boundary fixture and the 902,614-byte format maximum. | Set the genesis fuzz cap to 902,615. Seed-corpus policy remains with the owner. |

**Missing tests**

- Invalid composite key whose raw bytes match the account address, as above.
- Unsupported transaction key suite followed by a truncated keys payload, asserting the existing `KeySuite` error.

**Anything to simplify**

- The missing-payout vector currently rejects through a reframed `AccountCount`. Use a fixture ending inside the payout region if the case is meant to demonstrate payout truncation directly.
- Keep the shared key-payload reader and writer. Both have two callers.

**Unverified:** Rust tests, Clippy, and fuzz execution. Cargo could not create its build directory in the read-only checkout. Workspace formatting passed. The separate fuzz formatting check flagged the new target’s one-line `let … else` and existing targets with the same style.
## Round 1 responses

Codex approves with fixes. It independently reproduced both bodies, all 17 rejection edits and the chain ID, and found no High. Round 2 checks the new case and the reader change.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Medium | No case isolates an invalid composite key | **Applied.** The new case `key-invalid` is one account whose Ed25519 half is the identity (a small-order point) and whose address is A1 of exactly those bytes. It is refused as `KeyInvalid { index: 0 }`, so an implementation that only hashes the raw key would fail it. The test writes A1 out by hand and first checks it against `Address::wallet_account` for a valid key. |
| 2 | Low | Sharing the keys reader turned a cut after an unknown suite from `KeySuite` into `Truncated` | **Applied.** Both call sites read and check the suite before `Keys::read`, which now reads only the key and the fingerprint. `unknown_suite_rejected` asserts `KeySuite` for keys cut right after the suite. |
| 3 | Low | The nightly cap of 16,456 bytes excludes large genesis bodies | **Applied.** `nightly.yml` gives `protocol_genesis_decode` 902,615: one past the largest body (127 members, 512 accounts with keys). Seeds still wait for the owner. |

Simplify:
- **The missing-payout case:** applied. `one-payout-short`, refused only through a reframed `AccountCount`, is replaced by `payouts-cut`: bytes cut inside the payouts, refused there as `Truncated { at: 5476, len: 5492 }`. With `truncated` also pinned exactly, every case now has an exact error, so the `Option` in the test is deleted.
- **Keep the shared keys reader and writer:** kept.

Fuzz formatting: the new target's one-line `let … else` matches the existing targets, and `cargo fmt --all` does not cover `fuzz/`. It is left as it is.

Tests: protocol 36 passed. The fuzz targets `protocol_transaction_decode` and `protocol_genesis_decode` ran 30 s each (13.9M and 15.9M runs) with no finding. Clippy is clean.

Rules: none added. One test case was removed (`one-payout-short`) and two were added (`payouts-cut`, `key-invalid`).

## Round 2 (commit 5b78e3a), verbatim

**Verdict: approve.** All round-one fixes hold.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| — | — | No findings | — | — |

- `Genesis::decode` and `encode` match the Genesis table and D-2’s body checks. The decoder bounds the committee and account counts before allocating, uses `checked_add` for balances, and rejects trailing bytes. I reproduced the published `chain_id` and verified that Commonware `2a4fd93` hashes the tag followed by the exact body bytes. The address helper preserves the A1 preimage and `wallet_account` output. [Genesis codec](/home/nate/kestrel-wt/review/crates/protocol/src/genesis.rs:110) · [A1 helper](/home/nate/kestrel-wt/review/crates/crypto/src/address.rs:34)
- I replayed all 18 published rejection edits. `key-invalid` isolates the invalid key: its sole account has the correct A1 hash for the supplied bytes, and the composite decoder rejects the Ed25519 identity as small-order. Both decoders check the suite before `Keys::read`, and the transaction test covers a cut immediately after the unsupported suite. `payouts-cut` fails inside the payout field. The fuzz target checks exact re-encoding, and its nightly input cap is one byte above the 902,614-byte maximum. [Rejection cases](/home/nate/kestrel-wt/review/crates/protocol/src/genesis_tests.rs:173) · [Transaction regression](/home/nate/kestrel-wt/review/crates/protocol/src/tx_tests.rs:97) · [Nightly cap](/home/nate/kestrel-wt/review/.github/workflows/nightly.yml:48)
- The W1 split is safe in this diff. There is no production consumer of the genesis decoder, and `Scheme::new` requires an `AdmittedCommittee`. **Unverified:** PR 2’s admission before trusting genesis state. [Consensus scheme](/home/nate/kestrel-wt/review/crates/consensus/src/scheme.rs:180)

**Missing tests**

- Optional: mirror the transaction regression in genesis by cutting immediately after an unsupported suite and asserting `KeySuite`.

**Anything to simplify**

- None. The shared key reader and writer each have two callers.

Cached test binaries passed 36 protocol and 52 crypto unit tests. Workspace formatting and `git diff --check` passed. **Unverified:** a fresh build, Clippy, and fuzz execution from this read-only checkout.
## Round 2 responses

Codex approves with no findings (2 of 3 rounds used). The optional missing test is added without another round: `key_suite_refused_before_keys_are_read` cuts a genesis body right after an unknown key suite and asserts `KeySuite`. Protocol tests: 37 passed, and Clippy is clean.
