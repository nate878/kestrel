# 0016: The trust window is gated on the staking accountability invariant

Date: 2026-12-08
Status: accepted

## Context

Decision 0013 set a 154 h window from unbonding alone. Codex round 1 found that a window bounded by unbonding protects the wallet only if a bonded committee that signs a fork is actually slashable. The signer spec's D4 table covers conflicts within one view only, and certified time carries validator timestamp error. It also found that 0013 let a checkpoint override an anchor when catch-up data was missing.

## Decision

- **Gate.** Checkpoints and the window are enabled only after the M3 staking spec states and proves an accountability invariant, and the owner approves it:
  - fork evidence across views (open finding F2, closed before M5);
  - evidence inclusion within E;
  - historical stake liability through unbonding and redelegation.
- **Window** = U − E − K − J = 168 − 12 − 2 − 1 = 153 h, where J is validator timestamp error. The values are testnet defaults.
- **Precedence.** A usable anchor is never overridden. Missing catch-up data is reported, never used to jump to a checkpoint. A checkpoint is adopted only when there is no usable anchor.
- Conflicts are checked before lower checkpoints are filtered out.
- M2 has a fixed committee and no unbonding, so its anchors do not expire.
- Supersedes 0013. Owner direction, 2026-12-08.

## Alternatives considered

- **Keep 0013's window unconditionally:** it relies on evidence the protocol does not yet define.
- **Shorten the window instead:** no length is safe without the invariant.

## Consequences

M3 checkpoints depend on the staking spec's proof. Until it is approved, a wallet offline longer than an anchor's reach in M3 has no automatic path back. F2 is tracked in `docs/STATUS.md`.
