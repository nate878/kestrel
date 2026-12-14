**Verdict: Reject.** Startup can modify an installation it refuses, and K3 takes a blocking lock on the vote path.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [recover.rs:174](/home/nate/kestrel-wt/pr6c/crates/execution/src/store/recover.rs:174), D2 | Refused starts can change storage. | An absent config protects empty and record-only directories. With config present, Q1 checks only the partition, then Commonware `Metadata::init` opens both blobs and can create a missing copy or truncate an invalid one. Q1 syncs twice even before rejecting an ID mismatch. G4 can create missing boundary blobs and repair or rewind storage before a wrong-genesis or missing-record refusal. `Record::open` checks both names, but Commonware can still truncate an invalid copy before refusal. | Validate required storage, chain ID and signer record through a read-only preflight before G4 repairs. Preserve K5’s explicit retirement write. Correct the README and STATUS claims. |
| Medium | [own_votes.rs:39](/home/nate/kestrel-wt/pr6c/crates/node/src/own_votes.rs:39), K3 | Raising the cell can block voting. | Commonware reexports Tokio `watch`. `send_if_modified` takes a write lock that competes with `borrow_and_update`. Record I/O holds no guard. The maximum survives coalescing, but intermediate epochs can be skipped. | Use an atomic maximum with a wakeup that preserves pending notifications. Document coalescing. |
| Medium | `voter/actor.rs:1166`, K3 | Replay can leave BINDING stale. | After a crash before the first BINDING write, Commonware skips votes at or below the AP6 floor before reporting them. With no subsequent vote, BINDING stays stale. | Report durable own-vote epochs before the floor filter while preserving state replay behavior. |
| Low | [limits.rs:68](/home/nate/kestrel-wt/pr6c/crates/node/src/limits.rs:68), D2 | An inherited soft limit above `OPEN_MAX` stays above the cap. | The pointers are valid. The branch only raises, then returns the larger value. [Apple’s `OPEN_MAX` definition](https://github.com/apple-oss-distributions/xnu/blob/main/bsd/sys/syslimits.h) | Set whenever current differs from target. |

K1 gates key release, K5 awaits both syncs, and public nodes skip the record. `Running::stopped` resolves on returned writer and record errors. Actual engine shutdown is **unverified** in 6c. The typed voter uses the matching vote codec and sends independently of batcher drops. The wrapper preserves recipients, bytes, priority and rejection. G4 ties the retained tip to the WAL digest after Y5 and pruning. AP6’s round order and decode bounds match the pinned codecs. R3 requests a monotonic one-hour minimum through the serialized writer and exits on error.

**Missing tests** · Existing assertions can fail, but execution is **unverified** in this read-only review.

- Snapshot blobs across partial-store, missing-record and wrong-genesis refusals, including interrupted G4.
- Inject record-sync and prune errors and assert `stopped()` resolves.
- Raise during a pending record sync and replay a durable vote below the AP6 floor.
- Exercise notarize and finalize with production `Commit`, and start after handover and pruning.
- Exercise soft-limit changes in a subprocess. The current test can pass without changing the limit.