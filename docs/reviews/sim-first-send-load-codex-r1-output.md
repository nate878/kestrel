## Verdict: Approve with fixes

The funding retry and queue changes address the reported stall. The 45% check uses offered load rather than finalized throughput, so reduced throughput cannot hide the regression. One simulator correctness issue remains when the reference validator falls behind.

### Findings

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `sim/src/load.rs:383–396` | The committed nonce is monotonic, but knowledge of committed keys can regress. | After observing nonce 1 with stored keys, the generator can switch to a lagging member reporting nonce 0 without keys. After `STALE`, it sends nonce 1 with keys again. Execution rejects this as `KeysStored` (`crates/execution/src/ledger/execute.rs:457–461`). This wastes offered load and can delay recovery. | Derive key inclusion and window size from the retained committed nonce. These genesis accounts start without keys, and every successful outgoing transfer stores them. |
| Low | `sim/src/load.rs:382` | A storage or corruption error silently suppresses a load attempt. This is pre-existing in the retained lookup. | `view.account(&address).await.ok()??` discards the error. `crates/execution/src/ledger/execute.rs:95,128–145` explicitly distinguishes storage faults and corruption from missing accounts. A simulation could produce misleading measurements instead of reporting the fault. | Propagate the error to the simulation failure path with account context. Keep genuine absence separate. |

### Missing tests

- Exercise the actual generator across a reference-member rollback from nonce 1 with keys to nonce 0 without keys, followed by `STALE`. Assert that the resulting transfer has nonce 1 and omits keys.
- Verify that a storage error during the generator’s account lookup fails the simulation.
- Test the offered-load boundary directly. For 6,000 offered transfers, 2,700 first sends must pass and 2,699 must fail, even if only 3,000 payments finalize.
- Test the meter with duplicate finalization reports, an unfinalized block and a block outside the measurement window. Each qualifying block must contribute its first sends exactly once.

### Anything to simplify

- Use the retained committed nonce as the single source of truth for both key inclusion and the sending window. No additional state is needed.
- Keep the `VecDeque` implementation. The existing account and nonce-window limits make a second indexing structure unnecessary.

### Verification

I checked the attached diff, hard rules, consensus T10/T11, execution’s nonce and key checks, and the vendored Commonware source pinned at `2a4fd93`, including Simplex’s finalization reporting in `actors/voter/actor.rs:1073,1144,1207`.

No changes to signing durability, quorum, block persistence, signature formats, production determinism or network-input bounds were identified. The 45% assertion is a simulator workload check. It does not change the consensus performance bars.

**Unverified:** Compilation, test execution, the reported benchmark figures, failing-first history and Linux/Windows runtime behavior. This was a static review in a read-only workspace.