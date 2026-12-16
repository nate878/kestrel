**Verdict: approve with fixes.** No High findings in round 3.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `crates/node/src/run.rs:52` | Consensus peer validation is incomplete. | A committee subset passes, and public `run` accepts unchecked consensus secondaries that Commonware admits inbound. | Require the full genesis key set and empty consensus secondaries. |
| Medium | `crates/cli/src/node.rs:42` | Startup can create a missing node directory or panic on an occupied port. | Commonware’s `storage/hold.rs:57–63` creates the directory and hold file. `lookup/actors/listener.rs:217–219` panics on bind failure, bypassing the CLI’s stop message. | Require an existing node directory and propagate the actual listener bind error. |
| Medium | `crates/node/src/net_tests.rs:72` | B1’s cross-chain test exercises namespace separation only. | Both endpoints sign under `CHAIN`. `OTHER` changes only D’s namespace, and the negative cases have no delivery controls. | Run D in a separate process with its own chain and add positive controls for both refusals. |
| Low | `crates/node/src/config.rs:151` | Genesis symlink refusal has a check/open race. | `symlink_metadata` checks a path that `read` reopens. | Open once with `O_NOFOLLOW`, then check and read that descriptor. |
| Low | `crates/node/src/run.rs:116` | Network errors are reported as invalid genesis. | `Stop::Genesis` prefixes peer and network errors with “the genesis file is invalid.” | Give configuration and network failures their own stop message. |

Pinned Commonware `2a4fd93` confirms the I1–I3 message and context, fail-closed verification, and port-zero secondaries with IP checks enabled and bounded queues. The zero-signature fallback fails ML-DSA decoding. The CLI uses the chain checked by the stores and K1, and the key-copy buffers zeroize. Windows CI exclusion, duplicate-port rejection, and receiver-capacity assertions are in place. Under nextest isolation, the K1 counter, wrong-genesis key-survival, and loopback tests check their stated cases. K6 has no remaining caller, and K5 retains UNBOUND and interrupted-retirement coverage.

**Unverified:** test execution and Windows CI results. Read-only access blocked the test build. Formatting and diff checks passed.