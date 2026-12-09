# 0018: Recent receipt proofs in M2; nonce advancement is never "verified"

Date: 2026-12-08
Status: accepted

## Context

Decision 0015 let M2 report a payment as verified when the sender's nonce advanced. Codex round 1 noted that a nonce shows only that some transaction with that nonce landed, not that this payment did, and it says nothing to a receiver.

## Decision

- **M2** builds recent receipt proofs: a receipt and its BMT branch in a block whose own finalization the wallet verifies (kind 0). It also builds saved proofs and the commit point, so "Sent ✓" and "Received ✓" always mean a verified receipt.
- A nonce advancing without a receipt is shown as "Included, unconfirmed", never as verified.
- Nodes keep headers, finalizations and receipts for the last hour, plus an account index over it, from M2.
- Old receipts through `history_root`, 7-day retention and the phrase restore stay M4–M5. Handoffs and checkpoints are M3, and revocation is M4, as in 0015.
- Supersedes 0015. Owner direction, 2026-12-08.

## Alternatives considered

- **Keep nonce-based verification in M2:** it can show a payment as verified when it was not.

## Consequences

M2 needs receipt serving and an account index for one hour. Every "✓" the wallet shows rests on a proof.
