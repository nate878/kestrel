# 0055: The roadmap after M1

Date: 2026-12-21
Status: accepted

## Context
M1's PRs 1 to 9 are merged. Before more is built, the owner set the order of the remaining work and removed from the start what a small friends testnet does not need: designs for very large validator sets, and the wallet's heavier trust machinery.

## Decision
Owner decisions, 2026-12-21:

- **No large-committee design at the start.** No rotating 1,000-seat committees and no 20,000-validator design. The current limits stay (19 consensus peers, 127-member committees) until real load says otherwise.
- **A simple wallet by default.** The wallet keeps the simple validator-signature check and trusts the user's own node by default. The heavy trust-window and checkpoint work becomes an opt-in feature after M5. In the owner's words: "Now it just over complicates everything."
- **Order of work:** steps 0 to 6 in `docs/ROADMAP.md`: dev setup; finish M1; M2; M3; M4; M6 when real traffic calls for it; M5 after the outside review.

This changes when things are built. It changes no spec rule.

### What it supersedes
**Decision 0018**, Decision, fourth bullet, only this part of its second sentence:
- "[Handoffs and] checkpoints are M3". Checkpoints move past M5. The sentence's "revocation is M4" was already superseded by 0025.

**Decision 0025:**
- its title and Decision, first bullet: only "in M3". Checkpoint adoption (C2–C6) and trust updates with revocation (A3–A6) move past M5.
- Decision, third bullet, first sentence: "The release-key tooling that signs trust updates moves to M3 with them." It moves past M5 with them.
- Consequences, first sentence: "M3 carries more wallet work (A3–A6, T5) and the release-key tooling."

### What still stands
- **From 0018:** recent receipt proofs in M2; a nonce is never shown as verified; handoffs in M3; old receipts, 7-day retention and the phrase restore in M4–M5.
- **From 0025:** checkpoints and trust updates ship together, never one without the other; both stay disabled until C0 holds; signed releases and coordinated restart are M4.

## Alternatives considered
- **Keep checkpoints and trust updates in M3 (0025):** it adds the most complex wallet work to the staking milestone, for a feature few testnet users need.
- **Drop them for good:** the formats are already fixed and tested, so an opt-in feature later costs little to keep possible.
- **Design for thousands of validators now:** no load calls for it, and it would complicate consensus and the wallet.

## Consequences
- M3 is smaller: staking, epochs, handoffs, slashing and F2.
- F2 is still needed in M3 for slashing, even though the trust window no longer waits on it.
- From M3, stake can unbond, and until the opt-in feature exists no trust window protects a wallet that has been offline longer than the unbonding period. Such a wallet relies on the user's own node. The M3 staking spec must say so.
- wallet-trust's rules are unchanged and stay in force. If trusting the user's own node should relax any check the wallet makes today, that is a spec change with its own approval.
- Revisit when real load nears a limit, or when users ask for a wallet that trusts no node.
