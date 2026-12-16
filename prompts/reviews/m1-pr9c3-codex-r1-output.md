# M1 PR 9c-3: Codex round 1 output

Prompt: `m1-pr9c3-codex-r1.md`, at commit 615b6dd. Reviewer: Codex CLI 0.172.0 (`codex exec -s read-only`, run locally; tests not run, read-only sandbox). Output, verbatim:


**Reject.** A finalized payment can go unconfirmed on an idle devnet, and `devnet.json` can redirect the wallet’s genesis trust.

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `crates/cli/src/send.rs:254` | An empty block can strand receipt search. | `proofs/build.rs:49` returns `Invalid` for receipt 0 of an empty block. `session.rs:393` marks those honest nodes bad, so the scan never reaches the payment’s later block. | Treat `Invalid` as a request-level miss. Give each height a bounded attempt and continue scanning. Test an empty block before the payment. |
| High | `crates/cli/src/devnet_trust.rs:83` | The node configuration can choose the trust root, contrary to X1b. | The wallet takes the genesis filename from `devnet.json`. A different valid genesis in the selected directory can supply the committee for subsequent E4 checks. | Pin the init-produced `genesis` path independently of the node list. |
| Medium | `crates/cli/src/account.rs:339`, `send.rs:269` | H2 payment checks are incomplete. | History marks any successful receipt from another sender `Received ✓` without checking the recipient or type. Send matches the transaction ID and status but omits the type check. | Require a matching transfer before saving it in `send`. Require the wallet’s sender and transfer type when reopening sent history. |
| Medium | `crates/cli/src/account.rs:146`, `wallet.rs:148` | The X1e lock covers only three wallet commands. | `receive`, `wallet create`, and `wallet restore` bypass selection and locking. The lock test calls `select` twice directly. | Use one command-scoped devnet guard and test contention between CLI processes under separate HOMEs. |
| Medium | `crates/cli/src/send.rs:241`, `session.rs:382` | The 30-second deadline is checked between sweeps. | A receipt sweep can add up to 16 seconds. The session’s 60-second budget starts before human confirmation. | Pass one absolute deadline through polling, receipt requests, and submit waits. |
| Medium | `.github/workflows/ci.yml:154`, `scripts/devnet-smoke.sh:70` | CI misses several claimed regressions. | The release test overwrites any selector created by `init` and checks effects only. Smoke matches independent substrings, and the foreign-node case can pass on handshake timeout. | Assert selector absence after `init`, observe selector access, match the exact transaction in history, and exercise wrong-chain proof rejection after connection. |
| Low | `crates/cli/src/output.rs:187`, `account.rs:121` | Some required labels and notices are lost. | Terminal streams share one label flag. JSON suppresses the committed chain-reset notice. | Label streams independently and include reset status in JSON. |

Static review confirmed proof/request binding, commit before balance and finality output, offline E4/H1 replay, and both W4 keys sharing Commonware’s two Metadata syncs. A key-2 mismatch stops `send` before signing. Pinned Commonware bounds the receive mailbox and verifies QMDB proofs and BMT leaf counts. I found no reachable Kestrel panic in the reviewed paths.

Both feature-tree checks passed. **Unverified:** live smoke, crash behavior, and mutation-test results. The formatter snapshots do not exercise the CLI’s proof or commit paths.
