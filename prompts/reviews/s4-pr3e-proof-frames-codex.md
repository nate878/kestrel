# Codex review: S4 PR 3e, proof frames at ingress (diff mode)

**Mode:** diff. Review `git diff origin/main...HEAD`: the wallet's `frame` module (`crates/wallet/src/frame/`), the node's frame ingress (`crates/node/src/proofs/frames.rs`), their tests, the vectors `crates/wallet/vectors/proof-frames.json`, and the fuzz targets `fuzz_proof_request` and `fuzz_proof_reply`.

**Spec:** `docs/spec/wallet-trust.md`, section "Proof request and reply" (merged in #37, with the owner's decisions of 2026-12-12), and B1; `docs/spec/storage.md` P2–P5. Decision 0026.

**Background.**
- The node's proof service (P1–P6) was merged in #36 over typed requests. This PR puts the frames in front of it: `Ingress::receive` decodes a request frame at ingress, and `Ingress::reply_frame` builds the reply frame from a job's answer.
- The anchor's finalization and committee record come from the node's consensus side, which is not wired yet (M1). For now the caller supplies them through a closure.
- The commits are a red commit, with the bodies stubbed and 18 tests failing, then the implementation.

**Please check:**
1. Request decoding matches P2 exactly:
   - frames shorter than 5 bytes or of another version are dropped;
   - every other malformed frame gets `invalid` with its `id`;
   - kind 0 is exactly 70 bytes and kind 1 exactly 50.
2. Reply decoding checks `REPLY_MAX` on the whole frame before anything is read, and each length field against its bound before its bytes are read: the proof by the kind asked for, the header at 249–1,024 bytes, the committee record, and the finalization remainder.
3. The reply-cap constants match the spec's arithmetic.
4. `Outstanding`:
   - it matches by peer and `id`;
   - duplicates, late replies and reused `id`s are refused;
   - a proof of the wrong kind, or for another account, block or index, is rejected;
   - an omitted bundle is accepted only for a named anchor.
5. The node omits the bundle only when the request named the exact anchor that proof uses, and re-checks the disabled flag just before sending. A reply over its bound sends nothing and disables proof serving (P5).
6. No panic or unbounded allocation can be reached from network input. That covers both decoders, `Outstanding` and the node's `receive` and `reply_frame`.
7. The tests and vectors check what their names claim. List any spec rule that has no test.

**Output** (about 500 words at most):
1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity (High, Medium, Low) | file:line or spec rule | issue | evidence | smallest fix. An empty table is fine.
3. Missing tests: one line each.
