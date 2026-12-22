# Codex review of S4 PR 3c (#34), store-side proof inputs

Reviewer: Codex (ran tests). Saved verbatim.

## Verdict — Approve with fixes

The proof-input implementation is sound. I found one resource-growth issue in pinned Commonware’s pruning implementation and a minor spec inconsistency. Neither invalidates the proofs.

Reviewed [PR #34](https://github.com/nate878/kestrel/pull/34), head `83c9b16` against `main` at `1c68220`, including Commonware `2a4fd93`.

## Findings

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `store/mod.rs:287`, M3; CW `merkle/persisted/full.rs:597–627` | Successive history prunes accumulate obsolete persisted pins indefinitely. | CW inserts new pins without removing obsolete ones. After 256 successive prunes and reopening, I measured 256 pin entries plus the boundary. Only one pin is required at boundary 256. New keys also trigger full metadata rewrites (`metadata/storage.rs:424–425,505–536`). | Report upstream and arrange bounded pin replacement before frequent production pruning. Add a repeated-pruning regression test. |
| Low | `docs/spec/storage.md:166`, G2 | G2 still says state-proof jobs and commits hold one lock. P1 describes the actual ownership model. | Both proof methods borrow `&self`, while commit consumes `self`. The publication lock protects `Tip` alone. | Update G2 to describe exclusive ownership consistently with P1. |

## Verification

**Tests first confirmed.** I ran `cargo test -p kestrel-execution --locked` with Rust 1.100.1 on both revisions.

| Revision | Passed | Failed | Ignored |
|---|---:|---:|---:|
| `45a55bc` | 72 | 3 | 3 |
| `83c9b16` | 75 | 0 | 3 |

Exactly the three specified tests failed against the stubs and passed at head.

- `receipt_inputs_at_published_tip`
- `inputs_at_published_tip_across_commit`
- `prune_during_proof_job`

I forced a fresh head compilation after Cargo initially reused the test-first binary across checkouts. The three ignored tests regenerate vectors.

**One step at the tip — verified.** Store ownership prevents commits or pruning from interleaving across the asynchronous reads. G2 updates `applied` and publishes only after durable archive storage. Certified pending blocks cannot leak into either proof.

**Kinds — verified.** The tip returns kind 0. Lower heights use `historical_proof(leaves = tip, loc = height)` with zero inactive peaks and forward-fold SHA-256, matching H1 and M4.

**Expired versus corruption — verified.** Above-tip requests, unavailable archive entries below the floor and pruned MMR leaves return `Expired`. An archive hole within the required interval returns `Corrupt`. G2 and G4 establish the invariant that makes such holes impossible in healthy storage.

**Pruning and restart — verified.** Both stores receive the same clamped boundary. Commonware persists pins before removing journal data. Additional isolated checks passed with either pruning order interrupted, including production-sized archive sections and a 4,096-node MMR blob boundary. An interrupted archive-first prune can temporarily leave older data provable, which P4 permits.

**Owned inputs — verified.** Copied state and receipt proofs survived subsequent pruning and commits. Receipt inputs are bounded by 403 receipts, two 1,024-byte headers and 122 history digests. The tests correctly exercise the wallet’s underlying BMT, MMR and scheme-1 state verification. Node-level admission limits and finalization handling remain **unverified**, as expected for PR 3d.

## Missing tests

- Persist the interrupted-prune and reopen cases for both ordering possibilities.
- Exercise missing archive entries at the floor and tip through fault injection.
- Verify copied present and absent state proofs across both pruning and subsequent commits.
- Check repeated pruning bounds persisted history metadata.

I exercised these scenarios independently without editing the repository.

## Possible simplifications

- For kind 0, reuse `block.header.clone()` as the anchor instead of reading and decoding the same archive entry twice.
- Consider avoiding the preliminary state lookup when Commonware’s `KeyNotFound` can safely select the absence-proof path.

Both checkouts remain clean. Nothing was pushed or modified in the project.
