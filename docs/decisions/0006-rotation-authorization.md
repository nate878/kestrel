# 0006: Rotation by offline authorization; never-reused key set; no proof of possession

Date: 2026-12-08
Status: accepted

## Context

The offline SLH-DSA authority key must authorize consensus key rotations. Ordinary transactions expire 10 minutes after their recent block reference, which is too tight for air-gapped signing. The hard rule says a restored or copied key is never reused.

## Decision

- **Offline part.** The authority key signs a fixed-layout rotation authorization: validator, `rotation_seq`, new key. It uses its own context role, `authority-rotate`, and needs no validity window. Replay is stopped by `rotation_seq`.
- **Online part.** Any account submits the authorization inside an ordinary transaction and pays the fee.
- **When it takes effect.** At the next committee freeze.
- **Never reused.** Execution keeps a never-pruned set of hashes of every consensus key ever registered or rotated to, and rejects any key in it.
- **No proof of possession** of the new key.

## Alternatives considered

- **The authority key signs the whole transaction:** rejected; the 10-minute window makes offline signing fragile.
- **Proof of possession (a new signing role):** rejected; it only prevents griefing, where someone front-runs a key into the set and the operator has to generate another.
- **Fence the key only by deleting it locally:** rejected; a backup copy could be registered again.

## Consequences

Rotation works with fully offline signing. The set grows by 32 bytes per key, forever. A front-runner can force an operator to generate another key; revisit with proof of possession if that happens.
