**Verdict: approve with fixes.** All 19 tests passed in the existing PR 5a executable. A fresh build, Clippy, and 5b startup behavior are unverified.

At the pinned Commonware revision, no partition, one absent copy, two empty copies, and a bad-checksum copy beside an empty copy all return `Missing`. A stray blob returns `Corrupt`. With one valid nonempty copy and one checksum failure, Open recovers the surviving contents subject to F1. `create` followed by `new_key` provisions successfully. `create` alone reopens as `Missing`.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [record.rs:170](/home/nate/kestrel-wt/pr5a/crates/signer/src/record.rs:170) | Open can change blobs before failing. | CW `metadata/storage.rs:232–242` truncates and syncs the damaged copy before Kestrel rejects the empty map. CW `storage/header.rs:443–481` also permits runtime Open to recreate a torn header despite both names passing the scan. | Use a CW existing-only open and defer repair until the signer record passes validation. |
| Medium | [record.rs:215](/home/nate/kestrel-wt/pr5a/crates/signer/src/record.rs:215) | Corruption escapes as `Metadata` or `Storage`. | Two bad checksums and oversized values become `Metadata`; a noncanonical partition entry becomes `Storage`. The README promises `Corrupt`. | Map explicit CW corruption variants to `Corrupt`, preserving their details. |
| Medium | [network.md:105](/home/nate/kestrel-wt/pr5a/docs/spec/network.md:105), [signer.md:301](/home/nate/kestrel-wt/pr5a/docs/spec/signer.md:301) | Startup and crash expectations still diverge. | D1/D2 provision every node and say record loss retires. K5 guarantees old contents until sync completion, although a valid rewrite can persist before the call returns. The failure table and T5 overstate rollback outcomes beyond K1’s predicates. | Limit records to voters, make record loss stop, allow either valid state during the first sync, and state T5’s snapshot prerequisites. |
| Low | [PR 5 plan:176](/home/nate/kestrel-wt/pr5a/docs/superpowers/plans/2026-12-13-m1-pr5-signer.md:176) | Live instructions retain old numbering and `Startup::Observe`. | K2 and K5 point to the correct new steps. The plan still directs 5b and PR 6 to use the deleted branch. | Update the active plan instructions. |
| Medium | `CLAUDE.md`, disk-input panics | The version panic remains reachable. | CW `metadata/storage.rs:126,383` panics at stored `MAX` on open and `MAX−1` on sync. The upstream draft now records both. | Return typed errors in CW. |

The damage tests can catch stale survivors, and the pre-reopen scan can catch eight-byte remnants. RNG and generation errors now retain context. No new signer-owned unzeroized copy surfaced. Commonware’s documented map and buffer copies remain.

**Missing tests**

- Remove either copy from a fully provisioned record and assert `Missing` with unchanged bytes and names.
- Check both damaged copies and a damaged copy beside an empty peer, including pre/post bytes.
- Assert exact retired blob lengths and typed version-overflow errors.