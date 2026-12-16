**Verdict: approve with fixes.** The normal provisioning and restart paths preserve the signing gate. A live `Provisioned` handle can still undo retirement when the storage backend permits overlapping handles.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | [provision.rs:47](/home/nate/kestrel-wt/pr9a/crates/signer/src/provision.rs:47) | A stale `Provisioned` handle can write a retired key back as bound. | Keep the K7 handle, reopen the same partition, and retire through the second handle. K8 then writes its cached KEY to both copies, and K1 can return it. Pinned CW deterministic storage permits both handles and publishes their snapshots independently. CW’s file backends reject duplicate opens within one storage instance. | Enforce exclusive ownership of the partition from K7 through K8 and add a regression for the stale handle. |
| Low | [provision_tests.rs:157](/home/nate/kestrel-wt/pr9a/crates/signer/src/provision_tests.rs:157) | K7’s crash checks still omit key identity. | The unbound cases assert KEY presence and `Startup::Unbound`. Only K8’s voting branch compares against the exported public key. The damaged-copy test also checks presence alone. | Compare `stored_public()` with the exported key on every successful reopen. |

Verified against CW `2a4fd93`. `Metadata::init` creates both blob names before the first record sync. Zero syncs reopen as `Missing`, one completed K7 sync reopens unbound, and one completed K8 sync reopens bound. `check_copies` rejects stray blobs before reporting absent copies. Open rejects malformed UNBOUND and unknown keys in a present record.

K1 stops before loading an unbound key. `record_vote` requires K1 authorization. K6 durably retires the old key and removes UNBOUND before writing a fresh bound key. The round‑2 K6 test checks that replacement after its first sync. The public API exposes `bind` only on `Provisioned`. K7 and K6 share `draw()`, accept no secret argument, and the `Debug` implementations redact. The round‑1 zeroization exception applies to CW’s ordinary metadata buffers and the test-only sim queue.

P1’s K6 deletion is correct. The sim verifies the exported key and binds before store creation. Genesis still precedes K7 in the sim. There are no Rust callers of `Record::create`.

**Verification:** 57 signer tests, the node’s unbound-stop test, and P1 passed using existing binaries. The compile-fail doctest and 9b‑2’s init proofs are **unverified**.