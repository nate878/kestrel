**Verdict: reject.** Finding 2 is resolved in the wiring. Finding 3’s fail-stop claim is correct, but its claimed exception to the code rule has no basis in `CLAUDE.md`. The full diff also permits a committee from a different genesis to vote under the running chain ID.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [engine.rs:162](/home/nate/kestrel-wt/pr6d/crates/node/src/engine.rs:162) / quorum | The engine can use the wrong frozen stake. | `start` checks the store against its genesis. `engine` independently admits `Config::genesis` and passes that committee to `Scheme::new` with `running.chain_id`. A second valid genesis with the same keys and different weights can change which certificates pass verification under that chain ID. | Compare `chain_id(&config.genesis)` with `running.chain_id` before opening archives. |
| High | [CLAUDE.md:73](/home/nate/kestrel-wt/pr6d/CLAUDE.md:73) / finding 3 | Reachable disk errors still panic. | Pinned CW uses `expect` on marshal anchor put/sync and voter journal open/replay. `catch_panics = false` propagates the unwind through the runner, satisfying fail-stop. Q7 covers the named proof invariants. The code rule contains no vendor exception. | Propagate those CW errors into `Stop` and validate the floor before construction. Apply the repeat-High rule and report this area to the owner before another patch. |

The engine awaits delivery, marshal, shards and Simplex. Each exit maps to a `Stop`. CW’s task guard recursively cancels descendants on return or abort. Both resolvers are inside that tree. Marshal also exits when its backfill resolver closes the handler mailbox. Accepted store requests finish under the writer by design.

The abort test can fail on the old wiring because `first_pause` survives and contributes a positive gauge. The gauge measures task cancellation. It does not establish that in-flight store work finished. Formatting and diff whitespace checks passed. Test execution on this commit is **unverified**.

**Missing tests**

- Reject a second valid genesis with the same validator keys and different weights.
- Independently end delivery, marshal, shards and Simplex and assert `Stop` and sibling cancellation.
- Abort during delivery and verify store consistency after accepted work finishes.
- Inject anchor write/sync and journal open/replay failures and assert the startup result.