# 0007: Coordinated restart deferred to M4; chain ID is the genesis hash

Date: 2026-12-08
Status: accepted

## Context

The signer spec drafted a coordinated restart by state export: signed reports, a declaration ID, a restart genesis with replacement keys, and adoption on each node. Two Codex review rounds kept finding gaps in it, and each fix added machinery. The testnet does not need it before M4, when the design already plans a halt-and-restart drill.

## Decision

- **Deferred to M4.** Coordinated restart is specified in M4. Until then, a halted testnet is reset with a fresh genesis and fresh keys.
- **Removed from the signer spec:**
  - the restart report and restart genesis formats;
  - the `authority-restart-report` and `release-genesis` roles;
  - adoption and rebinding;
  - tests T7 and T11.
- **Authority keys** sign key rotations only. The consensus key signs votes and the validator handshake.
- **Chain ID.** Every chain's ID is `SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`, including the first genesis and every testnet reset, so a reset always gets a fresh ID and no old-chain signature counts.
- **Rotation** (R1–R4) stays specified and is built in M3. In M2 a retired validator sits out until M3 or a testnet reset.

## Alternatives considered

- **Finish the restart spec now:** rejected; it grew mechanisms faster than it closed findings, for a path the testnet can replace with a reset.
- **Owner-chosen chain ID:** rejected; it relies on the owner to avoid reuse.

## Consequences

The signer spec covers only honest-crash safety, retirement, rotation and halt detection. A halt before M4 costs a testnet reset, including balances.

**Inputs for M4:**
- the Codex findings on the restart rules (`prompts/reviews/signer-spec-codex-findings.md`, rounds 1 and 2);
- the owner's direction that a restart gives every validator a fresh key, carried in its authority-signed report.
