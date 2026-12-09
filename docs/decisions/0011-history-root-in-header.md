# 0011: A history root in every header

Date: 2026-12-08
Status: accepted

## Context

The wallet must verify a 6-day-old receipt after validators have pruned signatures and certificates (kept for 1 hour). The design wants receipt proofs of about 1–2 KB. Without an accumulator, a proof walks parent links from the receipt's block to a kept certificate, or validators keep every certificate for 7 days.

## Decision

- Every header carries `history_root`: the root of a Commonware MMR (`storage::merkle::mmr`, SHA-256, `ForwardFold` bagging) over the block digests of all earlier heights. This is the FlyClient and Zcash ZIP-221 pattern.
- A receipt proves back to any later certified header with about 43 hashes (about 1.4 KB) over 7 days of blocks.
- Validators compute it from M2, because it is a header field. Wallets use it from M4–M5 (decision 0015).
- The owner approved this new mechanism on 2026-12-08.

## Alternatives considered

- **Keep headers for 7 days plus a certificate every N blocks:** no new field, but proofs of about 250 KB or more, saved per payment.
- **Keep all certificates for 7 days:** about 35 KB per proof and up to about 84 GB of certificates at full load, beyond the disk budget.

## Consequences

Receipt proofs stay small and verifiable offline, and validators keep only the MMR nodes for the 7-day window plus pinned peaks. The MMR verifier is Commonware's and builds without `std`. A change to Commonware's MMR hashing would change every root, so the pin and the test vectors guard it.
