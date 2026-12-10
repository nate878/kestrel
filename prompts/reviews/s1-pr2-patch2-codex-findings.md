# Codex findings: S1 PR 2 (#17), Patch 2 weighted post-quantum certificate scheme

Reviewer: Codex, diff mode, ran the tests. Prompt: `prompts/reviews/s1-pr2-patch2-codex.md`. Saved verbatim below.

---

**Verdict — approve with fixes.** Reviewed PR #17 at `f601eb9` against `main` and Commonware `2a4fd93`.

The quorum path is sound. `CommitteeVerifier` checks bitmap length, signature count, weight, then every composite signature. `Scheme` delegates to it. Commonware’s seat thresholds govern readiness under W3, and V6 assembly still requires weight ≥ Q. W1 and Q use `u128`. Signing requires an admitted committee and a `ValidatorConsensus` key, uses C4’s exact message and vote context deterministically, and returns `None` for non-members or signing errors. `ValidatorKey` decoding uses the canonical composite decoder, and its identity verifier always rejects.

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `certificate.rs:41–48` / V7 | The decoder allocates before both length bounds are checked. | Commonware allocates the bitmap before Kestrel reads `k`. That allocation is at most 16 bytes for a valid committee configuration. An in-range `k` that disagrees with the bitmap can also allocate and read the signature vector before rejection. | Read the bounded bitmap and `k` into fixed-size scratch space, check bounds and popcount, then allocate. |
| Low | `scheme.rs:56` / V11 | Consensus vote IDs exist only in tests and vectors. | The consensus calls to `message_id` use a test-side reconstruction of M. The signature-mutation test hashes the same inputs twice. | Expose a subject-based vote ID using the production `vote_message` and vote context, then use it in the vectors. |
| Low | `tests/scheme.rs:163–178` / V4 | The imported noncanonical fixtures can pass without exercising canonical rejection. | They pair each fixture’s key and signature with an unrelated notarize message and vote context. Ordinary signature verification can reject them even if the canonical checks regress. The two locally generated malleation cases do exercise the intended path. | Give each encoding case a valid control under the identical key, message and context. |

### Missing tests

- Assert that oversized or inconsistent certificate counts fail before signature allocation, and that sub-quorum weight triggers zero signature checks.
- Exercise V10 through Commonware’s batcher reporter and assert that changed signature bytes on the same subject produce no equivocation evidence.
- Change signature bytes on a decoded vote and assert that the production vote ID stays the same.

### Anything to simplify

- Compute the bitmap popcount once after checking its length.
- Reuse the validated committee total for the W1 cap check.

Linux `cargo test --locked -p kestrel-consensus` passed 37 tests with one ignored. The red commit reproduced 35 failures, including one caused by absent vector files. Both fuzz targets compiled, and `kestrel-sim` had zero tests. I verified that the pinned voter syncs its journal before publishing votes. Crash-at-write behavior, WSL2 durability, and end-to-end epoch handoff and executed-block finalization are **unverified**. The reported fuzz campaigns are **unverified** locally. Native Windows CI excludes this crate under the repository’s WSL2 policy. [PR and CI](https://github.com/nate878/kestrel/pull/17/checks)
