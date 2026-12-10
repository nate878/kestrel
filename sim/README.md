# kestrel-sim

Owns the single deterministic simulation suite (consensus spec "Test plan", T1–T17), built on Commonware's deterministic runtime and simulated network.

**Spec:** `docs/spec/consensus.md` ("Test plan"). Each scenario cites the rules it checks.

## What runs

Every node is Commonware's real Simplex engine from `vendor/commonware-consensus` (voter, batcher and resolver, with Patches 3 and 4) over Kestrel's `Scheme` (Patches 1 and 2). The application and reporter are Commonware's mocks: payloads are digests carried by an in-memory relay, not coded blocks (see Limits). The leader configuration is O-C6's (`engine_config_is_pinned`).

The crate is test-only: `lib.rs` is `#![cfg(test)]` and every dependency is a dev-dependency, so the suite adds no crate and no feature (Commonware's `mocks`) to a node build.

## Layout

- `committee.rs`: deterministic composite keys, admitted committees and each member's `Scheme`.
- `network.rs`: the simulated network, its three channels and the "home" link profile (NA/EU regions, 20–40 ms within and 45–60 ms across, 10 ms jitter, 50 Mbps up and 300 Mbps down).
- `node.rs`: one validator. Certification succeeds only after the block is written and synced to the node's block store (B3's application side).
- `ledger.rs`: watches every honest node's vote channel and judges each vote as it is released: D4 conflicts by signer and view slot, and finalize votes released before their block was synced (B3).
- `harness.rs`: `Sim` (network, nodes, kill and restart, journal snapshot and restore) and `check_run`, the checks every scenario ends with: one finalized block per view and no skipped finalized view, every accepted certificate passes V5, no honest D4 conflict, no early finalize.
- `forge.rs`: proposals, votes and certificates signed as any member, and artifacts planted in a member's voter journal.
- `scenarios/`: one file per spec test.

## Scenarios

| Test | File | Checks |
| --- | --- | --- |
| baseline | `healthy.rs` | n = 7, home profile, 50 views |
| T1 | `t01_twins.rs` | CW's twins cases at n = 4 and 7, equal and skewed weights; 4 sampled cases each in PR CI, the full campaign nightly (`--run-ignored only`) |
| T2 | `t02_skewed.rs` | the f heaviest, then the f lightest, offline at n = 7 and 13; every finalization weighs at least Q |
| T12 | `t12_rollback.rs` | a journal restored from a copy double-votes; peers report D4 evidence |
| T13 | `t13_replay.rs` | conflicting own votes stop the member at replay; at and below the replay floor they are skipped and never reported |
| T14 | `t14_acceptance.rs` | five forged certificates are rejected by every member |
| V10 | `v10_equivocation.rs` | one subject with changed signature bytes gives no evidence through CW's batcher and reporter |

## Invariants

- Every run is reproducible from its seed.
- A panic in any node fails the run, as `catch_panics = false` stops a node; only T13 catches one member's replay panic to watch the rest continue.
- Long runs happen in the nightly workflow, not by hand.

## Limits

- Blocks are digests, not coded blocks: marshal's coded dissemination and reconstruction (B1, B2) are not simulated. B3 is checked at each finalize release against the node's synced block store.
- A second *valid* signature over one subject (hedged ML-DSA) is not tested in V10: `kestrel-crypto` signs votes deterministically and exposes no hedged vote signer.
