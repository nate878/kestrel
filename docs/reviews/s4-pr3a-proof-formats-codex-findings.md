# Codex review: S4 PR 3a, #31 at `239222d`

Reviewer: Codex, with tests run. Saved verbatim on 2026-12-11. The owner's instructions on it are recorded in `docs/STATUS.md`.

---

**Verdict: approve with fixes.** Both locked test suites pass on PR #31 head `239222d`. The test-first commit `966a7f0` failed exactly the expected 15 tests, and all 15 passed on head.

| Command | `966a7f0` | `239222d` |
|---|---|---|
| `cargo test -p kestrel-wallet --locked` | All 13 active tests failed | 13 passed, 1 ignored |
| `cargo test -p kestrel-execution --locked` | 61 passed, 2 failed, 3 ignored | 63 passed, 3 ignored |

The two execution failures were `history_proof_unavailable_outside_window` and `history_prune_keeps_root_and_proofs`. The classifier, damaged-boundary and 99/100-block replay tests passed on both revisions. Cargo reused the red binaries on the first head run. I cleared the two crates’ build artifacts and confirmed both rebuilt from the head checkout before recording the results. Both worktrees were clean. Nothing was pushed.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [state.rs:55](/workspace/kestrel/crates/wallet/src/proof/state.rs:55) | `StateProof::encode` can emit bytes its decoder refuses under B1. | It checks the present value and total body size. The embedded digest count and values inside exclusion proofs bypass the encoder checks. | Validate the embedded counts and values before encoding either body variant. |
| Medium | [receipt.rs:149](/workspace/kestrel/crates/wallet/src/proof/receipt.rs:149) | Receipt verification leaves request matching to the caller. | `verify` takes only the anchor. A valid kind-1 proof for any block covered by that anchor can return `Ok`. | Require the requested block identity in a request-facing verifier and compare it with `Verified` before accepting the response. |
| Low | [receipt.rs:123](/workspace/kestrel/crates/wallet/src/proof/receipt.rs:123) | The decoder checks the minimum header length after reading and copying the header. | The 1,024-byte maximum is checked first. `Header::decode` checks the 249-byte minimum after `to_vec()`. | Check the minimum before `take`. |
| Low | [Wallet-trust receipt format](/workspace/kestrel/docs/spec/wallet-trust.md:146) | The successful receipt vectors use unsupported receipt versions. | The kind-0 and kind-1 vectors begin their receipts with `0x9d` and `0xfd`. The spec fixes `0x01`, and the decoder treats all 132 bytes as opaque. | Check the receipt version and regenerate the positive vectors with version-1 receipts. |

I checked the decoder maxima and verifier paths against Commonware `2a4fd93`. Both decoders check the whole input and their B1 maxima before reading the governed fields. Commonware enforces the 122-digest limit and exact body consumption. S1 binds the requested account and scheme-1 root for presence and both absence forms. H1 binds kind 0 to the accepted anchor, kind 1 to that anchor’s history root at its height, and both kinds to the proved header’s receipt root and claimed index. I found no reachable panic in the decoder and verifier paths I inspected. The state vectors cover S1 and Q5’s one-key case, with expected outcomes set independently of verification.

`History::proof` checks `oldest ≤ height < leaves ≤ current_leaves` before building and maps `ElementPruned` and `RangeOutOfBounds` to non-corrupt `Unavailable`. The wire-level `expired` reply and continued node operation are **unverified** because the request handler is deferred to a later PR. [P4](/workspace/kestrel/docs/spec/storage.md:223)

**Missing tests**

- Encoder refusal for out-of-bounds embedded state proof fields.
- A valid receipt proof for a different block than requested.
- Receipt version validation with a valid inclusion branch.
- An end-to-end `expired` reply followed by a successful request to the same node.

**Simplify**

- Return the verified state value from the existing body match to avoid cloning it twice.
