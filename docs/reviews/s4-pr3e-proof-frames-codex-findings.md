# Codex review: S4 PR 3e, proof frames at ingress

Reviewer: Codex (local CLI, read-only sandbox; tests not run). Round 1, verbatim.

**Verdict: request changes.** P5’s disabled check runs too early, and two published proof vectors fail verification against their bundled anchors.

Static review confirms P2’s 70- and 50-byte request layouts, the ingress drop above 128 bytes, and `invalid` with the original ID for other admitted malformed requests. The reply decoder checks the 524,288-byte cap first and bounds each field before copying it. The maximum reply adds up to 505,102 bytes. `Outstanding` matches by peer and ID, retires matched requests, and checks the requested proof kind and subject. I found no network-input path to a panic or unbounded allocation in the reviewed code. **Tests and fuzz runs are unverified** in the read-only sandbox.

| Severity | File / rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `crates/node/src/proofs/frames.rs:88` / P5 | A proof can still be sent after serving is disabled. | The flag is read before header decoding, the certificate callback, and frame encoding. Another job can disable serving during that work. | Keep the early check and recheck after successful encoding, immediately before handing off the bytes. Replace the reply with `busy` when disabled. |
| Medium | `frames.rs:104` / wallet-trust committee flag | The certificate callback can produce a terminal bundle without its committee record, or attach one to a nonterminal header. | `reply_frame` forwards the callback’s `Option` directly. | Carry trusted terminal classification alongside the certificate and enforce the required presence before encoding. |
| Medium | `crates/wallet/src/frame/vectors.rs:139` | Two positive vectors pair proofs with unrelated anchors. | The state proof’s scheme-1 commitment differs from the bundled header’s root. The kind-0 receipt proves block 9 and bundles block 12. The test checks framing only. | Use matching headers and assert that each proof verifies against its fixture anchor. |
| Low | `crates/node/src/proofs/frame_tests.rs:175` | The status test can pass with the wrong job’s answer. | It takes the answer for ID 11, attaches it to ID 12, and never exercises the disabled behavior promised by its comment. | Await ID 12’s own answer and give the disabled case its own assertion. |

**Missing tests**

- P5 — Disable serving during certificate lookup and assert the otherwise valid reply becomes `busy`.
- Terminal bundle — Reject a missing terminal record and an unexpected nonterminal record.
- Wallet trust — Reject an omitted bundle when the named anchor is no longer usable. The existing test checks only the named digest.
- Wallet trust — Exercise E4 on a present bundle and enforce the actual verifying committee’s finalization bound before certificate decoding.
- Wallet command — Charge dropped bytes to B2 and try the next peer after a rejection or refusal status.
- `Outstanding` — Refuse ID reuse after completion and timeout. The existing test attempts reuse while the first request is pending.
- Transport wiring — Exercise the channel backlog, per-peer rate limit, and network message limit when wired.

## Applied (test-first; red commit, then the fix)

- **High (P5 re-check):** the disabled flag is now checked after the anchor lookup and encoding, just before the bytes are handed off. This follows the owner's #36 decision ("re-check immediately before sending, no lock"). Test: `disabled_during_assembly_answers_busy`.
- **Medium (committee flag):** `reply_frame` refuses a bundle whose committee record does not match the anchor: it is present exactly for a terminal header, meaning a non-genesis header with a non-zero `next_committee`. The refusal is treated like a failed self-check: nothing is sent and serving is disabled (P5). `Header` now reads `next_committee`. Test: `committee_record_only_for_terminal_anchor`.
- **Medium (vectors):** each proof in `vectors/proof-frames.json` now verifies against the anchor it is sent with or names, asserted while the vectors are generated. The state proof's anchor commits to its root, and the terminal case is a kind-0 receipt proof whose own header is terminal.
- **Low (status test):** `status_replies_keep_their_id` uses each request's own answer. The disabled case has its own test.
- **Missing test, `id` reuse:** `id` reuse after an answer or a timeout is now refused, to any peer.
- **Missing tests left for later:**
  - an omitted bundle whose named anchor is no longer usable, E4 on a present bundle, and the verifying committee's finalization bound: these need the wallet's E4 and E6, which are not implemented yet;
  - charging dropped bytes to B2 and moving to the next peer: this needs the wallet's command layer;
  - transport backlog, per-peer rate and message limit: these come with M1 wiring.

## Round 2

Reviewer: Codex (local CLI, read-only sandbox; tests not run). Verbatim.

**Verdict: approve with fixes.** The final check gates encoded proofs, and the committee-presence rule is correct for valid headers. The last commit introduces a P5 regression for queued status replies.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [frames.rs:88](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr3e/crates/node/src/proofs/frames.rs:88) | Queued statuses can bypass the P5 disabled check. | If serving is disabled after the builder hands off `Invalid` or `Expired`, `reply_frame` returns that status. P5 requires `Busy`. The previous entry check covered this case. | Restore the entry check, keep the post-encode check, and test disabling after a queued status is ready. |
| Low | [frame_tests.rs:228](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr3e/crates/node/src/proofs/frame_tests.rs:228) | Terminal bundle handling is only partly exercised. | The frame path tests an unexpected record on a nonterminal anchor. The terminal and genesis cases call only the classifier. A guard that rejects only unexpected records would pass. | Drive a terminal anchor through `reply_frame` with and without its record. Assert that the record is emitted in the first case and serving is disabled in the second. |
| Low | [vectors.rs:185](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr3e/crates/wallet/src/frame/vectors.rs:185) | The terminal reply has no matching published request. | Reply ID 2 now proves block 12, while request ID 2 asks for block 9. `Outstanding` would reject the pair as `OtherReceipt`. | Add a block-12 request with its own ID and use that ID in the terminal reply. |

**Tests unverified.** The read-only sandbox prevented running the Rust suite. By inspection, the two new node regressions would fail with the old assembler, which returns a proof in both cases. The revised status test corrects its setup, and the ID-reuse assertions exercise existing behavior.

A read-only check of the published bytes confirmed both receipt branches and their anchor bindings, plus the state proof’s scheme-1 commitment. The old state and terminal receipt vectors fail their respective anchor-binding checks. The full QMDB verifier remains unverified.
## Applied after round 2 (test-first)

- **Medium:** the final disabled check now covers every reply, statuses included. A queued `invalid` or `expired` goes out as `busy` once serving is disabled. Test: `disabled_after_status_answers_busy`.
- **Low:** `committee_record_only_for_terminal_anchor` drives `reply_frame` with a terminal anchor, both with its record (which is sent) and without it (which is refused and disables serving). A guard that refused only unexpected records now fails it.
- **Low:** the frame vectors gain a request for receipt 1 of block 12, with `id` 3, and the terminal reply answers it.
