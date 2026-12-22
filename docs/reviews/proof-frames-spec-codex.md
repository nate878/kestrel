# Codex review: proof request and reply frames (spec)

This is a spec review for my own project, Kestrel: a small proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`). The project rules are in the attached `CLAUDE.md`; please treat its hard rules as fixed.

**Mode:** spec, round 1.

**What this change does:** it specifies the bytes a wallet sends to ask a node for a proof, and the bytes the node replies with. Until now B1 bounded only the request size (128 bytes). The node's proof service (S4 PR 3d, #36) works on typed requests, and decoding at ingress waits for this spec.

- **Request:**
  - a version byte, a wallet-chosen `id` and the digest of the newest anchor the wallet holds;
  - a kind byte, then either the account (state proof) or the height and receipt index (receipt proof).

  A request is a fixed 70 or 50 bytes.
- **Reply:** the echoed `id` and a status: proof, `invalid`, `expired` or `busy`. A proof reply carries the existing state or receipt proof format, then the existing anchor bundle. The bundle is left out when the wallet already holds the tip.
- A frame too short to carry an `id`, or of another version, is dropped unanswered.

**Attached:**
- `CLAUDE.md`
- `docs/spec/wallet-trust.md`: the new "Proof request and reply" section; State proof, Receipt proof, S1, S2, H1, P1, B1, B2, Changelog
- `docs/spec/storage.md`: P2–P5 and Limits
- `docs/decisions/0026-proof-request-and-reply-frames.md`
- the spec diff: `git diff main...spec/proof-frames`

## Decisions already made (please don't reopen)

1. The state and receipt proof formats and the anchor bundle (wallet-trust, already approved).
2. The Limits table and P2's order: the frame bound, then the aggregate rate, then decoding, then checks against memory.
3. Receipt lookup by `tx_id` or by account is out of scope; it gets its own spec.

## Questions for the review

1. **Exactness.** Is every field's size, order and allowed value stated? Could two different byte strings decode to the same request or reply?
2. **Bounds.** Is the reply bound right, and can the wallet check it before allocating, given that the finalization runs to the end of the frame?
3. **The held digest.** Is "omit the bundle exactly when `held` equals the tip's digest" sound? Can a node omit it wrongly without the wallet noticing? What should the wallet do if a reply omits the bundle but the wallet holds no anchor with that digest?
4. **`id` handling.** Are unknown or duplicate `id`s handled safely and within the budgets (B2)? Is dropping unanswerable frames, rather than answering them, right?
5. **Fit with P2–P5.** Can every `invalid` or `expired` decision listed be made without a storage lookup, except the receipt-index check, which happens inside the job?
6. **Tests.** Are the named vectors, fuzz targets and tests enough to pin the format?
7. **Simplicity.** Is any field unnecessary?

## Guidelines

- Check claims against the attached files and the pinned Commonware source.
- Mark anything you could not check as "unverified".
- Please don't suggest protocols that need n ≥ 5f+1.
- Please don't reopen settled decisions unless one conflicts with a hard rule.

## Output

About 800 words at most.

1. Verdict: approve, approve with fixes, or request changes.
2. A findings table: severity | spec rule | issue | evidence | smallest fix.
3. Missing tests or vectors: one line each.
4. Possible simplifications: one line each.
