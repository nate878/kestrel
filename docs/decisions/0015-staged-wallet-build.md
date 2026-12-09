# 0015: All wallet-trust formats fixed now; wallet built in stages

Date: 2026-12-08
Status: superseded by 0018

## Context

The wallet-trust spec defines header fields, proofs, checkpoints and key revocation. Validators write the header and storage formats from the first block, so those formats cannot wait. Building every wallet flow in M2 would delay the friends testnet.

## Decision

- Every format in `docs/spec/wallet-trust.md` is fixed now, and validators produce `receipts_root`, `history_root` and `next_committee` from M2.
- **M2:** the wallet verifies finality certificates and balance and absence proofs, with the freshness promise. A sent payment is verified by the sender's nonce in a certified state.
- **M3:** epoch handoff, catch-up, checkpoints and the trust window.
- **M4:** trust updates and revocation, with signed releases.
- **M4–M5:** receipt proofs, recent and old, saved proofs, the history promise, retention and the 7-day phrase restore.
- Spike S4 still tests every format before M1.
- Decided by the owner on 2026-12-08.

## Alternatives considered

- **Build everything in M2:** delays the friends testnet for flows a fixed set of friends does not need.
- **Defer the formats too:** a later header change would be a hard fork or a reset.

## Consequences

Before M4, `kestrel history` labels entries unverified, and only balances and nonces are verified. The formats are measured in S4, so later milestones build against settled layouts.
