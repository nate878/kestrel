# 0010: Stop on conflicting own votes at replay (Patch 4)

Date: 2026-12-08
Status: accepted

## Context

Codex's re-review found that Commonware's replay does not stop on two own notarizes, or two own finalizes, with different proposals for one view.
- A second notarize proposal is ignored with a warning (`consensus/src/simplex/actors/voter/slot.rs:105-118`).
- Finalizes are not compared (`round.rs:833-845`).

The voter never writes such a pair, so one in the journal is corruption. The hard rule says corruption stops the node. F1 covers only checksum failures that recovery repairs as torn writes, so it does not cover this.

## Decision

- **Patch 4.** Add a small patch to `Round::replay`: keep the first replayed own notarize and own finalize proposal per round, and panic on a later own vote of the same kind with a different proposal.
  - Certificates are not compared.
  - Views at or below the replay floor are skipped as today; they are finalized and never signed again.
- **Upstream.** File the change upstream as issue draft 3 in `docs/spec/consensus.md`, and drop the patch when upstream merges an equivalent check.

## Alternatives considered

- **Upstream issue only, with F1 widened to cover it:** rejected; it leaves a known corruption case running until M5.
- **Kestrel decodes and scans the voter journal before starting the engine:** rejected; new machinery tied to Commonware's journal format.
- **Treat the pair as harmless because the restored round refuses to sign again:** rejected; it contradicts "corruption stops the node".

## Consequences

The patch is a few lines in a file Kestrel already patches, and it adds nothing for operators. The pair is caught only in views replay restores. Revisit if upstream takes a different approach.
