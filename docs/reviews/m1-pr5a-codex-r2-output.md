**Verdict: reject.** A lost signer record can still open as an empty record. This repeats round 1’s fail-open finding, so the repository’s same-spot rule calls for stopping and reporting to the owner. D-4’s two-sync rule works as decided.

K5 and K6 step 3 call `commit`. `create` is the provisioning exception. Its first sync writes a valid 12-byte record, which `open` accepts. K3 belongs to 5b and is unverified. In pinned Commonware, replacement marks both copies modified, insertion and removal set `key_order_changed`, and reopen initializes it to `next_version`. The strict `<` skip check forces the second rewrite after a layout change or reopen. The rule accounting correctly adds Open and Writes and removes K5’s dedicated second sync.

All 18 tests passed in the existing 5a executable. A fresh build and Clippy are unverified.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [record.rs:189](/home/nate/kestrel-wt/pr5a/crates/signer/src/record.rs:189) | The only non-empty copy can be corrupt and `open` still succeeds. | The preflight rejects no partition, stray blobs and all-zero-length copies. With one CRC-invalid copy and one empty or absent copy, CW accepts the empty copy, resets the invalid one and returns an empty map (`metadata/storage.rs:99–125,164–168,232–242`). | Require a validated, persisted copy during CW recovery. Preserve the valid 12-byte provisioning record. |
| Medium | [K5 and failure table](/home/nate/kestrel-wt/pr5a/docs/spec/signer.md:290) | Crash and startup guarantees are overstated. | A tear during the first sync can leave the old key selected. The removed value is zeroized before the first sync. A missing record errors before K1, and CW can recreate a missing physical blob. | Describe recovery from the first durable sync, document the actual drop order, and align Open, the failure table and network D2. |
| Medium | [retire_tests.rs:249](/home/nate/kestrel-wt/pr5a/crates/signer/src/retire_tests.rs:249) | The damage test covers three completed 5a flows, with two cases per flow. | Damaging either copy can expose a stale survivor or fail the length assertion. The test misses K3’s replacement-only path, and expected state comes from the handle under test. | Assert the intended KEY and BINDING independently. Add both damage cases for K3 in 5b. |
| Low | [retire.rs:64](/home/nate/kestrel-wt/pr5a/crates/signer/src/retire.rs:64) | Key-generation errors lose context. | RNG errors lose their cause. Key derivation reports an invalid stored key. | Preserve the RNG cause and label derivation as generation. |

The README, STATUS and consensus draft carry D-4’s F1 scope. Copy identity and validation status alone cannot distinguish a tear from later damage. CW’s known version-overflow panics and plain KEY map and encode buffers remain. I found no new signer-owned unzeroized copy.

**Missing tests**

- Reject a sole CRC-invalid copy with an empty or absent peer.
- Damage each copy after a K3 replacement.
- Check raw lengths and eight-byte remnants before reopening.