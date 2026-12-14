# M1 PR 6a: Codex findings

## Round 1 (reject; `m1-pr6a-codex-r1.md`, output `m1-pr6a-codex-r1-output.md`)

| # | Severity | Finding | Verified | Action |
| --- | --- | --- | --- | --- |
| 1 | High | `Block::new` did not bind the body to the header. The digest names the header alone, so CW's trusted fetch path (`marshal/coding/types.rs:318-350`) could carry other transactions, or another canonical context, under the same digest. | Yes. | Fixed with no new rule: execution's `bind` is split, and its body items (`tx_root`, and the context: empty for genesis, `context_digest` otherwise) become `bind_body`, which `Block::new` also runs. Test `body_bound_to_its_header` (another transaction list, and another canonical context, under the same header); without the call it fails. |
| 2 | High | `QUEUE = 64` did not cap the store task's queue: a `futures` sender clone gets one guaranteed slot, and `ask` cloned one per call. | Yes (futures `mpsc` semantics). | Fixed: CW's re-exported bounded `mpsc` (tokio's), and a caller reserves its place before it builds its request; a caller cancelled while waiting takes none. Tests `queue_never_exceeds_its_bound` (the worker stalled, 3 × 64 callers each cancelled after one poll) and `queued_callers_see_the_stop` (a queued caller gets `Fatal`, the handle resolves with the error, the slot is empty). |
| 3 | Medium | The sim's charge counted work the store skipped. | Yes. | Fixed: nothing is charged for a missing parent, a foreign branch or a wrong height (as `sim/src/coded/certify.rs`), or for a delivery gap. A build is charged 2 (execute, then certify, D-3); a rebuild from the cache is the same, stated as an upper bound. `charge_counts_executed_blocks` covers the missing parent and the gap. |
| — | Tests | The length bound before the body; genesis's full commitment. | — | Added `length_bound_before_the_body` (the error is `InvalidLength`) and `genesis_commitment_is_consensus_genesis` (with `Block::genesis_commitment`, which 6d uses for Simplex's floor). The feature-gated charge test runs in CI from 6e, when the sim enables `kestrel-node/test-utils`. |

Genesis's zero `context_digest` is not added to `bind_body`: the store's `bind` does not check it either, and one rule serves both.
