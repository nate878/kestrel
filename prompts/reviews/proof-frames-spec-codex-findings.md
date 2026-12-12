# Codex review of the proof-frame spec (#37)

Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally at 94e3c9a). Saved verbatim.

**Verdict: request changes.** The request layouts and reply-size arithmetic check out. Before approval, specify how the wallet binds a reply to the requested receipt, resolves an omitted anchor, and enforces the receive bound.

| Severity | Spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | Reply checks, H1, P5 | A valid receipt proof for another index in the requested block can pass verification. | `ReceiptProof::verify` compares the height and verifies the branch at the proof’s own index. The state verifier already compares the requested account. [Receipt verifier](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr37/crates/wallet/src/proof/receipt.rs:162) | Require the reply to match the pending request’s account or `(height, index)`. Apply the same check in P5. |
| High | B1, B2 | The bound is **17,493 + `Finalization::max_encode_size(n)`**, or **335,604 bytes** at 128 members. The verifying committee may be unknown when the frame arrives. CW receives the record body before decoding the channel payload, and its size limit is network-wide. | The finalization bound adds a 130-byte proposal to the Patch 2 certificate bound. [Finalization sizing](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr37/vendor/commonware-consensus/src/simplex/types.rs:1503), [CW receive path](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-stream-2026.11.0/src/cups/protocol.rs:324) | Specify the transport receive cap with CW overhead accounted for. Apply the absolute reply cap to the received payload before proof decoding or copying. Borrow the bounded slices and check the finalization remainder against the trusted committee’s bound before certificate decoding. No finalization length field is needed. |
| High | Bundle, S2, E4–E6 | “The wallet did not ask to omit” supplies no acceptance rule. A peer can omit the bundle and return a proof valid against the wallet’s older anchor. For state proofs, an unchanged root can also make the same proof valid at both tips. | S1 binds to a state root. H1 binds receipts to an anchor. P2 judges freshness from certified time. [Frame rules](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr37/docs/spec/wallet-trust.md:210) | Compare `held` with the job’s copied anchor. On omission, require the exact nonzero digest sent in that request and a locally accepted anchor still eligible under E4/E6. If unavailable, reject and try the next node. Verify and report freshness against that anchor. Reserve zero for “no anchor.” |
| Medium | Reply checks, B2 | `id` alone leaves peer matching, duplicate replies, and reuse after timeout undefined. | The draft handles only IDs with no outstanding request. [Reply checks](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr37/docs/spec/wallet-trust.md:213) | Match authenticated peer/session plus `id`. Retire the request on completion or timeout and avoid reuse while late replies can arrive. Charge every received reply before filtering. Discards leave deadlines unchanged. |
| Medium | P2–P5 | P2 promises `invalid` for every malformed admitted frame, conflicting with the draft’s silent drops. The failure table also overstates which statuses are decided before lookup. | Syntax and ingress height checks need only bytes and memory. Receipt count and a prune after admission can require job inputs. [Storage P2–P5](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr37/docs/spec/storage.md:222) | Keep silent drops for short or foreign-version frames. Align P2 and the failure table with the in-job exceptions. State that `invalid` ends the attempt under P1. |
| Medium | Anchor bundle, E3–E5 | A new terminal tip’s bundle does not carry the committee record E4 requires. | [Anchor acceptance](/tmp/claude-1000/s/240215257329/scratchpad/wt/pr37/docs/spec/wallet-trust.md:286) | Reference the existing handoff flow for obtaining that record before accepting or using the proof. |

The 70- and 50-byte request layouts have one encoding per field tuple. Reply boundaries are also unique for a pending request if each slice is consumed exactly. CW’s exact decoder rejects leftovers, and its varint decoder rejects overlong encodings. Different valid certificates can still attest to the same anchor. [Exact decoding](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-codec-2026.11.0/src/codec.rs:330), [Varint decoding](/home/nate/.cargo/registry/src/index.crates.io-1949cf8c6b5b557f/commonware-codec-2026.11.0/src/varint.rs:119)

**Missing tests or vectors**

- Pin literal bytes for both request kinds and both proof kinds. Fuzz decode/re-encode equality, bad tags, truncation, and trailing bytes at every boundary.
- Exercise maximum and maximum-plus-one reply sizes, oversized finalization tails, and receive rejection before proof allocation.
- Cover same-block wrong index, missing or unusable held anchor, and omission while the tip advances during a job.
- Cover wrong-peer, duplicate, and late replies under B2, plus drop-versus-`invalid` precedence under P2.

**Possible simplifications**

- `proof_len` fits in `u16`. Keep the length prefix so the wallet can check the proof slice before decoding.
- Use “proof” consistently for status 0 and reserve `kind` for request and inner-proof tags.

**Tests: unverified.** The read-only sandbox precluded running Cargo tests or fuzzers. The frame vectors and targets are planned in this spec-only diff.

## Round 2

Reviewer: Claude (advisor), ran the wallet tests. Codex had run out of credits.

- `receipt_proof_for_other_index_rejected` verified.
- 18 wallet tests pass.
- The spec decisions are applied.
- The owner merged the PR (#37).
