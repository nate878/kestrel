# 0013: Checkpoint trust window and anchor precedence

Date: 2026-12-08
Status: superseded by 0016

## Context

A committee whose stake has unbonded can sign a fake history without penalty. A wallet must stop trusting an old anchor before that happens, and spike S4 must prove a balance from a checkpoint up to 6 days old.

## Decision

Proposed with the wallet-trust spec; it takes effect when the owner approves the spec.

- An anchor, whether the wallet's own latest verified header or a checkpoint, is usable while `now < T + 154 h`, where T is its certified time and 154 h = 7 days unbonding − 12 h evidence margin − 2 h clock margin.
- Checkpoints are issued at least every 72 h. Each names a terminal header at most 6 h old.
- A wallet with a usable anchor of its own catches up through handoffs and never adopts a checkpoint over it. A checkpoint that conflicts with verified history raises a trust alarm.
- The margins are testnet defaults that S4 tunes (spec open question 3).

## Alternatives considered

- **Cosmos-style two-thirds of unbonding (about 4.7 days):** fails the 6-day S4 bar.
- **Trust checkpoints over the wallet's own chain:** a compromised checkpoint key could then redirect online wallets.

## Consequences

A wallet with an up-to-date checkpoint always has at least 76 h of slack. The window relies on conflicting finalizations being slashable within 12 h, including conflicts across views, which the staking spec must define (spec open question 1).
