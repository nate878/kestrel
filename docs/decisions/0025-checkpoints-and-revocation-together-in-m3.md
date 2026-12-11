# 0025: Checkpoint adoption and trust updates ship together in M3

Date: 2026-12-11
Status: accepted

## Context

Decision 0018 (after 0015) placed checkpoints and the trust window in M3 and trust updates and revocation (wallet-trust A3–A6) in M4. A wallet built to that plan could adopt a checkpoint signed by the checkpoint key C for a whole milestone before it could learn that C was revoked. A compromised C would then have no remedy short of a new binary.

## Decision

- The wallet ships checkpoint adoption (C2–C6) and trust updates with revocation (A3–A6) together, in M3. No wallet release depends on checkpoints before it can process a revocation.
- Both stay disabled until the staking spec's accountability invariant holds (C0), including open finding F2 (fork evidence across views).
- The release-key tooling that signs trust updates moves to M3 with them. Signed releases and coordinated restart (`release-binary`, `release-genesis`) stay M4.
- Supersedes 0018's placement of revocation in M4. The rest of 0018 stands. Owner direction, 2026-12-11.

## Alternatives considered

- **Keep revocation in M4:** for one milestone, wallets would depend on checkpoints they could not revoke.
- **Ship checkpoints in M3 and revocation as soon as it is ready:** it leaves the same gap if revocation slips.

## Consequences

M3 carries more wallet work (A3–A6, T5) and the release-key tooling. M4 keeps signed releases and coordinated restart. If F2 slips, both features slip together, and wallets keep using catch-up (E5) from the binary's pinned anchors.
