# 0043: K3's sender wrapper through `LimitedSender` (correcting decision 0041's D-1)

Date: 2026-12-14
Status: accepted (decided by Claude on the owner's standing instructions, 2026-12-14; for the owner's review)

## Context
- **D-1 as written can't be built.** Decision 0041's D-1 has `OwnVotes<S>` override `Sender::send`. At the pin that is impossible: `Sender` has a blanket implementation for every `LimitedSender` (`commonware-p2p src/lib.rs:218`, `impl<S: LimitedSender> Sender for S {}`), so a wrapper cannot provide its own `send`.
- **The default `send`** (`lib.rs:194-213`) calls `check(recipients)`. Only when that succeeds does it call the checked sender's `send(message)`. So a wrapper that only passes `check` through never sees the bytes of a vote whose every recipient is rate-limited.
- **The owner's notes:** own votes come from a path that cannot drop them, and the wrapper is transparent (the same bytes, the same rate-limit behaviour), proved by a test.
- **How the voter uses the channel:** it sends only through `WrappedSender::send`, which calls `Sender::send` (`p2p utils/codec.rs:52-72`). Nothing in the voter calls `check` on the vote channel (`simplex/actors/voter/`).

## Decision
- **`OwnVotes<S>` implements `LimitedSender`.**
  - Its `check` always succeeds, with an `OwnChecked` that holds the inner sender's checked sender, or nothing when the inner `check` refused every recipient.
  - `OwnChecked::recipients` is the inner one's, or empty.
  - `OwnChecked::send(message)` first raises the latest-epoch cell from the vote's subject. It then forwards the same bytes to the inner checked sender, or answers `Unreliable::rejected()` when there is none.
- **Through `Sender::send`,** the voter's only call, the result equals the inner sender's in every case:
  - the same recipients, or none when all are rate-limited;
  - the same bytes;
  - the same priority.
- **The one difference:** `OwnVotes::check` returns `Ok` where the inner `check` returns its retry time. No caller of the vote channel uses that.
- **The tests (6c):**
  - `own_votes_seen_before_rate_limits`: an inner sender whose `check` refuses every peer; the cell still rises.
  - `own_votes_wrapper_is_transparent`: for allowed, partly limited and fully limited recipients, `Sender::send` through the wrapper returns what the bare sender returns, and the inner sender receives the same bytes and priority.
- This is the pattern the sim's own vote-channel wrappers already use (`sim/src/coded/votes.rs` `Sent`, `sim/src/coded/gate.rs` `Gated`).

## Alternatives considered
- **A Commonware patch** so the voter reports its own votes: not needed.
- **Accepting that a fully rate-limited vote goes unseen** (relying on the next vote, or on replay at restart): rejected, as it weakens K3 against the owner's requirement 10 decision.

## Consequences
- Decision 0041's D-1 mechanism is corrected; its guarantee (the path never drops an own vote, and never delays voting) is unchanged.
- Signer K3's text ("a transparent wrapper on the vote channel's sender") stands.
