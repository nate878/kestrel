**Verdict — approve with fixes.**

In the reviewed paths, only K8 can make the original provisioned key eligible to sign. K1 stops at UNBOUND, `record_vote` requires K1 authorization, K5 removes KEY and UNBOUND together, and K6 completes retirement before drawing a replacement. `bind` consumes `Provisioned`. The signer API accepts no secret bytes, K6 and K7 share `draw()`, and the `Debug` implementations redact secrets.

Verified against Commonware `2a4fd93`. `Metadata::init` opens both blobs before the first record sync. `check_copies` rejects stray blobs before reporting a missing copy, and `open` distinguishes a decoded empty record from malformed UNBOUND. P1’s K6 deletion follows decision 0054. There are no remaining Rust calls to `Record::create`.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `crates/signer/src/provision.rs:80` | Secret copies lack zeroization. | `.to_vec()` gives `Metadata` a plain `Vec`, as does K6 at `retire.rs:71`. CW also retains serialized buffers (`metadata/storage.rs:520–578`). The sim draw queue holds another plain copy. | Use zeroizing storage for the metadata value and sim queue. Cover serialized copies in CW’s buffer layer. |
| Medium | `crates/signer/src/provision_tests.rs:150` | The one-sync checks can pass without proving the first write landed. | K7 accepts `Missing` and K8 accepts the old state after one successful sync. CW alternates copies and opens the higher valid version. | Assert exact states at 0, 1 and 2 syncs, including the original public key. At each cut, check whether `start` can return `Vote`. |
| Medium | `sim/src/coded/run.rs:112` | The sim skips the approved pre-genesis ordering. | Genesis is encoded from `Validators` before provisioning at line 166. `node.rs:72` also creates the store before K7. | Keep the queued draw, collect K7 handles, build genesis from their exported keys, then bind and create stores. |
| Low | `crates/signer/src/record_tests.rs:120` | The unknown-key test exercises malformed UNBOUND. | Tag 3 is now recognized. | Use tag 4 to exercise the unknown-key rejection. |

**Unverified:** Runtime test and doctest results. `interrupted_init_leaves_nothing` is absent from this diff’s implementation scope.