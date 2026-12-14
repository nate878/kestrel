**Verdict: reject.** With both blobs intact, K5’s two syncs rewrite both copies, including after reopen. Commonware’s skip condition uses a strict `<` comparison, and shrinking rewrites resize before syncing. K6 draws 64 bytes from the runtime RNG and stages KEY and BINDING together. A stop before its commit leaves the prior durable state. The existing signer executable passed all 14 tests. A fresh build and 5b startup behavior are unverified.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [record.rs:163](/home/nate/kestrel-wt/pr5a/crates/signer/src/record.rs:163), K5 / D2 | Losing the newer copy after K5 step 1 can expose the retired key to K1. A lost record can also open empty. | The scan accepts any blob. CW `metadata/storage.rs:99–125,164–168,232–242` creates missing copies, accepts zero-length copies, and falls back after bad CRC. A surviving older KEY+BINDING can win, and an unrelated blob can yield an empty record. | Require the expected blob names and a valid versioned copy. Use a fail-closed CW open mode that refuses a voting key on degraded recovery. |
| Medium | [record.rs:185](/home/nate/kestrel-wt/pr5a/crates/signer/src/record.rs:185), strict decoding | Oversized values return `Metadata`, and duplicate keys can hide malformed values. | CW `storage.rs:210–224` rejects values over 68 before signer decoding and silently replaces duplicate map entries. | Map CW corruption to `Corrupt` and reject duplicates in CW’s loader. |
| Medium | CW `metadata/storage.rs:126,383` | A checksummed on-disk version can panic on open or sync. | Both increments use `checked_add(...).expect(...)`. Signer layout indexing is length-guarded. | Return corruption or version exhaustion from CW. |
| Medium | [retire.rs:67](/home/nate/kestrel-wt/pr5a/crates/signer/src/retire.rs:67) | Zeroization is incomplete. | `.to_vec()` hands CW a plain allocation. CW also reuses encoded buffers, and `IoBufMut::clear` resets only length. `Record`’s `Debug` exposes no secret. | Use a zeroizing value codec and scrub CW buffers on shrink and release. |
| Low | [record.rs:208](/home/nate/kestrel-wt/pr5a/crates/signer/src/record.rs:208) | Closed behavior differs from the comment. | Accessors still return ordinary values, and `new_key` can draw before checking `Closed` on an empty closed handle. | Check availability before drawing and document accessor behavior. |

Sequential `create` refuses existing blobs. Concurrent provisioning can race the scan and init, so serialize those operations. Decision 0040, network D2, README and STATUS overstate open’s guarantees. K5 also specifies dropping the in-memory key after both syncs, while the code drops the removed value before the first.

**Missing tests**

- Lose or corrupt the newer copy after K5 step 1. Exercise unrelated and zero-length blobs.
- Check exact raw blob lengths and contents before reopen. Reopen can erase a bad tail, and scanning for all 64 bytes misses partial remnants.
- Stop interrupted rotation before the replacement sync, when skipping K5 step 2 is still observable.
- Cover oversized values, a full-size KEY with a wrong embedded length, duplicate keys, version overflow, and failed writes followed by reuse.