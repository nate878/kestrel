**Verdict — approve with fixes.**

Under D2’s single-provisioner flow, only `Provisioned::bind` can make the original key eligible to sign. K1 stops at UNBOUND, `record_vote` requires K1 authorization, and K6 completes K5 before drawing a replacement. K5 removes KEY and UNBOUND in the same write. K6 and K7 share `draw()`, the public signer API accepts no secret bytes, and the existing `Debug` implementations redact secret material. The round 1 zeroization ruling leaves plain copies in Commonware’s metadata map and buffers and in the sim queue.

Pinned Commonware `2a4fd93` creates both blob names before the first metadata sync and selects the newest valid copy. The round 1 assertions now distinguish zero syncs from one completed sync. Open rejects stray blobs before missing copies and classifies malformed UNBOUND as corruption in a decoded record. The unknown-key fixture now uses tag 4.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [retire_tests.rs:149](/home/nate/kestrel-wt/pr9a/crates/signer/src/retire_tests.rs:149) | K6’s between-sync recovery lacks a direct test. | P1’s deletion follows 0054. The unit tests stop before the replacement write, interrupt retirement, or damage a copy after both replacement syncs. | Stop after the replacement’s first sync and assert that reopen holds the fresh bound key. |
| Low | [provision_tests.rs:150](/home/nate/kestrel-wt/pr9a/crates/signer/src/provision_tests.rs:150) | The crash test checks a weaker startup result than its comment claims. | Any non-`Vote` result passes the unbound cut, including retirement. The bound cut checks the stored public key and discards the key returned by K1. | Match `Startup::Unbound` exactly and compare the `Vote` key’s public key with the export. |

The sim now provisions and binds before store creation and checks the exported key against the committee seed. Genesis still precedes K7 in the sim, so 9b-2 owns end-to-end coverage of D2’s ordering. No Rust callers of `Record::create` remain.

**Unverified:** Test and doctest execution was blocked by the read-only filesystem. The downstream `init_provisions_then_binds` and `interrupted_init_leaves_nothing` tests are absent from this head.