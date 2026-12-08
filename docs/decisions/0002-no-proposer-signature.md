# 0002: No separate proposer signature

Date: 2026-12-08
Status: accepted

## Context

The design listed `proposal` as a signing role and slashed a "double proposal". Commonware Simplex sends a leader's proposal before the leader's notarize vote is durable. After a crash it may send a different payload for the same round, and says consumers must tolerate that (Commonware `consensus/src/simplex/mod.rs:886-891`, `actors/voter/actor.rs:781-796`). A signed proposal would turn an honest crash into slashable evidence.

## Decision

Kestrel blocks carry no proposer signature. A leader commits to a proposal only through its durable notarize vote, so a double proposal is a double vote. The signing roles are now `tx`, `vote` and `handshake`. The slashing table names double votes only.

## Alternatives considered

- **Journal a Kestrel proposal record before sending:** rejected; it adds a second durable write on the proposal path and new local machinery.
- **Keep the signature and exempt crash re-proposals from slashing:** rejected; the chain cannot tell a crash from equivocation.

## Consequences

This matches Commonware and needs no extra disk write. Proposal authenticity rests on the leader's notarize vote and the certificate. It would be revisited if a later protocol (for example batch spreading) needs a signed proposal; that protocol would then also need durable proposal state.
