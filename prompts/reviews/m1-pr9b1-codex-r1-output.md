**Verdict: reject.** The real transport exceeds C2’s queue budget, and the CLI’s new dependencies break the Windows CI build.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `crates/node/src/net.rs:93` | Receive queues exceed C2’s 320 MiB ceiling. | Pinned Commonware’s `lookup/config.rs:205` defaults to four retained sets. `lookup/network.rs:77` and `channels.rs:216` size mailboxes for all four. At 19/23 peers, capacity is 925,917,184 payload bytes. | Retain one set, remove validator-to-validator ingress tracking, and assert actual receiver capacity. Commonware counts the local identity toward the set limit. |
| High | `crates/cli/Cargo.toml:21` | Windows CI builds a Unix-only command. | CI still includes `kestrel-cli`, which now calls `raise_nofile`, gated by `cfg(unix)`. | Gate the node command and its dependencies to Unix. |
| Medium | `crates/node/src/config.rs:148` | The consensus allowlist trusts unchecked disk keys. | A valid noncommittee key in `nodes` is tracked. The engine checks its own voting key after networking starts. | Match configured keys to the genesis committee and the selected entry to K1’s key before starting either network. |
| Medium | `crates/node/src/net.rs:118` | Oversized config panics. | Commonware `tracker/ingress.rs:231–240` asserts the distinct peer count, including self. | Check the count before `track` and return a config error. |
| Medium | `crates/node/src/run_tests.rs:62` | The K1 regression test can miss an early bind. | It probes after the runner drains its tasks and closes their sockets. | Observe network startup while the runner is live. |
| Low | `crates/node/src/config.rs:144` | A plain genesis filename can resolve outside the devnet through a symlink. | `fs::read` follows it. | Require a regular genesis file inside the devnet directory. |

I1–I3 use the exact context and `union_unique`. `OnceLock` rejects conflicting initialization, unset verification fails closed, and the zero-signature fallback fails verification. `Random` has no production caller. Pinned lookup accepts loopback secondaries by source IP and never dials them.

D2 gates both networks on K1 and zeroizes the serialized key copy. Ordinary CLI stops print the reason and exit nonzero. `start_refuses_other_genesis` checks key survival. The loopback test exercises namespace separation within one process. K6 has no remaining caller, and K5 retains crash and UNBOUND coverage.

Formatting passed. Test execution and observed CLI exit codes are **unverified** because the filesystem is read-only.