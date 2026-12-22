## 1. Verdict: Approve with fixes

The diff changes development tooling and documentation only. No Kestrel hard rule is weakened, and no consensus, signing, execution, storage or network implementation changes. The vendored Commonware source identifies the expected `2a4fd93` pin. No upstream mechanism is relevant to these tooling changes.

The main concerns are the Stop hook’s cache and the review script’s failure paths.

## 2. Findings

| Severity | File:line | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `.claude/hooks/check_before_stop.py:54–73` | Hashing can exhaust memory before checks run. | `capture_output=True` buffers the entire binary diff, and `f.read()` loads each untracked file completely. A large untracked artifact can exhaust a home PC’s memory. | Stream file contents and diff output into the digest in bounded chunks. |
| Medium | `.claude/hooks/check_before_stop.py:30–81` | The cache can remember a pass for crates that were never checked. | Changed crates are selected before the initial hash. If another crate changes between selection and hashing, both hashes can match despite Cargo checking only the original crates. Subsequent stops skip everything. | Compute the initial hash before selecting changed crates. Retain the final comparison. |
| Medium | `scripts/codex-review.sh:94–105` | Failed automatic reviews can expose execution logs through the manual fallback. | After a failed invocation, the script instructs the owner to attach **all** other files, including `run.log` and potentially a partial `output.md`. These are outside the intended review inputs. | Explicitly list only the prepared input files for manual attachment. |
| Medium | `scripts/codex-review.sh:37–41,94–96` | Concurrent reviews can destroy or overwrite one another’s work. | Two invocations can select the same round before either saves its answer. The second deletes the first invocation’s working directory. Both can subsequently write the same permanent answer. | Reserve the round atomically with `mkdir` and refuse to overwrite an existing answer. |
| Low | `.claude/hooks/check_before_stop.py:108–110` | An optional cache write can turn successful checks into a hook error. | Unlike cache reads, writes do not catch `OSError`. A read-only Git directory or full disk causes an uncaught exception after Cargo succeeds. | Catch `OSError`, warn and leave the result uncached. |
| Low | `.claude/hooks/test_check_before_stop.py:108` | Test discovery fails on native Windows. | `os.geteuid()` is unavailable on Windows. The fake Cargo executable also assumes a POSIX shell. | Explicitly restrict these tests to POSIX or provide a Windows-compatible fake executable and permission check. |

## 3. Missing tests

- Change a second crate between package discovery and the initial hash, then verify its checks cannot be skipped.
- Exercise a large untracked file and binary diff under a memory limit.
- Simulate an unwritable cache destination after successful checks.
- Exercise review-script success, missing CLI, failed CLI, partial output and manual attachment selection using a fake Codex executable.
- Run two review preparations concurrently and verify neither loses its inputs or answer.
- Verify native Windows test discovery or an explicit platform skip.

No new chain-safety vectors or simulation cases are required by this diff.

## 4. Anything to simplify

- Generate the manual attachment list from the same file list already used to construct `prompt.md`.
- Consider replacing the CLI help-text matching with a direct invocation and a clearly handled failure path. The current checks depend on English help wording.

**Verification limits:** Bash syntax and Python parsing passed. Runtime tests, Windows behaviour and actual Codex CLI compatibility remain **unverified** because this review environment is read-only. The original reviewer agent’s findings were not attached, so their complete resolution is also **unverified**.