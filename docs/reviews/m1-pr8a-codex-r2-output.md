**Verdict — Reject, round 2.** State serving still masks a local consistency failure. This is a second High in the same area, so `CLAUDE.md` calls for stopping the patch cycle and reporting to the owner for a simpler design.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [serve.rs:185](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/serve.rs:185) | The state error allowlist hides local corruption. | `NotCommitBoundary` is normal for an arbitrary historical size. At the published operation count, the last operation must be a commit. CW’s `qmdb/mod.rs:299–343` returns the same error in both cases. `ItemOutOfRange` is also suppressed even though CW checks the request bounds before reading and can propagate that error from the internal offsets reader. | Classify misses against the locked journal bounds. Reject non-commit historical sizes and halt on a missing current commit or an out-of-range internal read. |
| Medium | [serve.rs:259](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/serve.rs:259) | Backfill can hide a missing block at the durable floor. | `retained_from()` returns the first indexed height. If the required first height is missing, the loop skips it. An empty index also skips the published tip, although `Offer` correctly stops on that absence. | Check the durable floor, as receipt serving and recovery already do. |
| Medium | [fetch.rs:30](/home/nate/kestrel-wt/pr8a/crates/node/src/sync/fetch.rs:30) | A live request can wait forever after acceptance. | CW retires the delivered subscriber on `Complete`. `Reply::accept` leaves the route’s sender registered, so a pending or subsequent `next()` stays open and a same-key submission fails until the original `Request` drops. | Close the matching route on acceptance, by subscriber ID. |

CW’s decoder and the serving fences bound peer-chosen keys. I found no additional sound-store error path to a halt. The four permits bound spawned reads, and CW polls ready serve completions before receiving another frame. The frame calculation correctly reserves 14 bytes, and `FETCH_BATCH = 129` lowers the buffered cap to 8,708 operations with the 8,192-operation window intact. The offer snapshot is lock-consistent, and a later marshal lookup can safely return busy. Subscriber IDs protect replacements, a full reply slot yields a retry, and the watcher closes outstanding routes on resolver exit. The sim uses the existing channel wrappers.

**Missing tests**

- Inject a missing current commit and a missing durable-floor block, then assert the serving halt reaches the engine.
- Through the real resolver, verify acceptance closes `next()`, same-key replacement survives cancellation, and shutdown wakes an outstanding request.
- Exercise `State::Boundary` in the codec round-trip and a successful offer with marshal’s actual tip finalization, deferred to 8c.

Current-head test execution is **unverified**.