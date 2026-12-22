# 0055: The roadmap after M1

Date: 2026-12-21
Status: accepted

## Context
M1's PRs 1 to 9 are merged. Before more is built, the owner set the order of the remaining work and left out of the start what a small friends testnet does not need: designs for very large validator sets, and the wallet's trust-window, checkpoint and trust-update work.

## Decision
Owner decisions, 2026-12-21:

- **No large-committee design at the start.** No rotating 1,000-seat committees and no 20,000-validator design. The current limits stay (19 consensus peers, 127-member committees) until real load says otherwise.
- **The wallet's trust-window, checkpoint and trust-update work is deferred.** It becomes an opt-in feature after M5. No wallet rule changes: the wallet keeps its existing validator-signature and receipt checks. In the owner's words: "Now it just over complicates everything."
- **Order of work:** steps 0 to 6 in `docs/ROADMAP.md`: dev setup; finish M1; M2; M3; M4; M6 when real traffic calls for it; M5 after the outside review.

This changes when things are built. It changes no spec rule.

### What it supersedes
**Decision 0018**, Decision, fourth bullet, only this part of its second sentence:
- "[Handoffs and] checkpoints are M3". Checkpoints move past M5. The sentence's "revocation is M4" was already superseded by 0025.

**Decision 0025:**
- its title and Decision, first bullet: only "in M3". Checkpoint adoption (C2–C6) and trust updates with revocation (A3–A6) move past M5.
- Decision, third bullet, first sentence: "The release-key tooling that signs trust updates moves to M3 with them." It moves past M5 with them.
- Consequences, first sentence: "M3 carries more wallet work (A3–A6, T5) and the release-key tooling."

**Decision 0016,** Consequences, first sentence: only that checkpoints are M3's.

**Decision 0030,** only the timing of live T1, which starts from a checkpoint: "Live T1's bytes are M3's" and "M3 repeats T1 live". It moves with checkpoint adoption.

### What still stands
- **From 0018:** recent receipt proofs in M2; a nonce is never shown as verified; handoffs in M3; old receipts, 7-day retention and the phrase restore in M4–M5.
- **From 0025:** checkpoints and trust updates ship together, never one without the other; both stay disabled until C0 holds; signed releases and coordinated restart are M4.

## Alternatives considered
- **Keep checkpoints and trust updates in M3 (0025):** it adds the most complex wallet work to the staking milestone, for a feature few testnet users need.
- **Drop them for good:** the formats are already specified, so an opt-in feature later costs little to keep possible.
- **Design for thousands of validators now:** no load calls for it, and it would complicate consensus and the wallet.

## Consequences
- M3 is smaller: staking, epochs, handoffs, slashing and F2.
- F2 is still needed in M3 for slashing, even though the trust window no longer waits on it.
- From M3, stake can unbond, and until the opt-in feature exists no trust window protects a wallet that has been offline longer than the unbonding period. The M3 staking spec must say so.
- wallet-trust's rules are unchanged. Its gate C0 stays closed until the opt-in feature, so the 153-hour window (C3) is not enabled in M3, and no wallet refuses an anchor for its age without a checkpoint to recover from.
- Revisit when real load nears a limit, or when users ask for the opt-in feature.
