# 0017: Release-key compromise model and what revocation undoes

Date: 2026-12-08
Status: superseded by 0020

## Context

Decision 0012 claimed that a compromised release key R could at worst trigger the hand-over to B early. Codex round 1 showed that R can also install an attacker's checkpoint key, which misleads any wallet that adopts a checkpoint. 0012 also did not say what revocation does to trust already established, whether a revocation survives a testnet reset, or how a binary's pins rank against stored state.

## Decision

- **Formats unchanged** from 0012: trust updates with sequence ranges below 2⁶³ for R, exactly 2⁶³ for R's pre-signed revocation, and above 2⁶³ for B.
- **Origin tracking.** Each anchor records its origin: 0 if it is rooted in the binary's pins, otherwise the `seq` of the update that installed the checkpoint key it descends from.
- **Revocation of R:**
  - clears the checkpoint key and adds R to a revoked set;
  - suspends every anchor whose origin is an R-installed key, and falls back to the last binary-rooted anchor;
  - leaves suspended anchors out of the monotonic and conflict checks;
  - marks saved proofs on suspended anchors "verified before revocation; not rechecked".
- **Network state survives chain resets.** The keys, `seq`, the revoked set and a `generation` number are kept across resets.
- **Binary precedence.** Binary pins win only with a higher (`generation`, `seq`) and no revoked key. A binary that pins a revoked authority is refused.
- Supersedes 0012. Owner direction, 2026-12-08. **New mechanisms, flagged:** origin tracking, the revoked set and `generation`.

## Alternatives considered

- **Revocation only clears C:** anchors adopted from an attacker's checkpoint would stay trusted.
- **Drop every anchor on revocation:** needlessly breaks wallets whose trust never touched R.
- **Re-key only through new chains:** a reset would then be needed for a key problem.

## Consequences

A compromised R can mislead only wallets without a usable anchor, and only until the revocation reaches them. The wallet stores an origin per anchor. A re-key after B is used needs a binary with a new generation.
