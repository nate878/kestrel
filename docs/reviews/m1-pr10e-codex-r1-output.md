# M1 PR 10e: Codex round 1 output (verbatim)

**Verdict: reject.** `status` publishes newly accepted anchors before the W2 commit, and the home screen converts trust alarms and storage failures into successful output.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [status.rs:103](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:103), [status.rs:278](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:278) · E4, W2 | Verified heights bypass the commit point. | `status` renders new anchors without committing. Home skips the commit when there is no wallet, yet still publishes the height. Pinned Commonware `Metadata::sync` is the durable commit boundary. | Commit the newest accepted anchor before either command publishes results, including without a wallet. Save a balance only for the wallet’s account. |
| High | [status.rs:199](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:199) · C5, W3, B2, X1e | Home turns fatal failures into exit 0. | The fallback catches trust alarms, budget exhaustion, corrupt chain storage, failed commits, and client-lock refusal. JSON drops the reason entirely. | Use the fallback only for an absent chain. Propagate fatal errors through `finish`. |
| High | [status.rs:44](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:44) · C5 | Conflicting certified replies can both appear verified. | Every reply is checked against the original anchor. Two different certified digests at the same newer height both pass that comparison, and `newest` picks one. | Check certified digests against earlier replies at the same height. Raise C5 before committing or rendering. |
| Medium | [status.rs:44](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:44) · P-4 | A silent first node can make home report offline while later nodes are live. | The first request can consume all 1.5 seconds. Later rows are marked “not asked.” | Give every eligible node a bounded opportunity within the shared deadline. |
| Medium | [status.rs:84](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:84), [main.rs:118](/home/nate/kestrel-wt/review/crates/cli/src/main.rs:118) · P-4, X1b | Query target and node selection differ from the contract. | Without a wallet the query uses a zero hash. Home ignores `--node`, and `status --node 3` labels the selected endpoint as node 0 after selection reindexes it. | Use genesis’s first account and carry the configured node index through selection and display. |
| Medium | [status.rs:69](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:69) · P1, P2 | Failure and freshness labels lose information. | Home calls all rejected proofs “offline,” and `status` suggests restarting the devnet when every proof failed verification. Neither applies P2’s stale mark. Future timestamps render as “now.” | Reuse P1’s failure reporting and P2’s freshness formatter. |
| Medium | [status.rs:230](/home/nate/kestrel-wt/review/crates/cli/src/status.rs:230), [account.rs:138](/home/nate/kestrel-wt/review/crates/cli/src/account.rs:138), [session.rs:360](/home/nate/kestrel-wt/review/crates/cli/src/session.rs:360) · X1e | Diagnostics interfere with the new output paths. | A reset notice claims stdout’s label before home can include height and node count. Reset and wrong-chain notices use plain text on JSON stderr. Home also drops the client lock before rendering. | Keep the lock through output and route notices through the command’s renderer. Update X1e to name both commands. |

**Missing tests**

- Exercise malformed replies, all-invalid replies, and two conflicting certified replies through both commands.
- Inject journal and Metadata failures and verify that no new height or balance is published. Cover the no-wallet path.
- Exercise a silent first node followed by a live node, and check `--node` routing and displayed IDs.
- Assert actual help, status, and home output with `--json`, `NO_COLOR`, a devnet reset, and client-lock contention.

**Anything to simplify**

- Derive the home menu from the grouped help list.
- Use one stream-label path that accepts the home title suffix.

I checked the pinned `2a4fd93` Commonware proof, bounded channel, and Metadata paths. The diff leaves validator signing durability, quorum, finalization, signature formats, and deterministic execution untouched. Test execution is **unverified** because Cargo could not write to the workspace. Windows CLI behavior under WSL2 is **unverified**. Native Windows is outside the existing CLI target matrix.
