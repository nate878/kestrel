# Tooling for Opus 5.6: Codex findings and responses

Round 1 of 1. Output: `tooling-opus-5-6-codex-r1-output.md`, on the diff `fea9819...77e8b68` (this branch without the pull request below it). Verdict: approve with fixes, no High.

| # | Severity | Finding | Response |
| --- | --- | --- | --- |
| 1 | Medium | Hashing can exhaust memory | **Fixed for untracked files,** now read in 1 MiB pieces. The diff of tracked files is still held whole: large artifacts are not tracked in this repository. |
| 2 | Medium | A crate changed between the listing and the hash counts as checked | **Fixed:** the hash is taken before the changed crates are listed. Test `test_crate_changed_after_the_listing_is_checked_next_time`. |
| 3 | Medium | The manual fallback could attach `run.log` | **Fixed:** the script says to attach the files that `prompt.md` lists, which are only the prepared inputs. |
| 4 | Medium | Two concurrent runs share a round | **Not fixed:** it needs two reviews of one branch in one worktree at once. Reserving a round would also block a rerun after a failed one. |
| 5 | Low | Failing to save the pass is an error | **Fixed:** it warns. Test `test_unwritable_record_does_not_fail_the_stop`. |
| 6 | Low | The tests fail on native Windows | **Fixed:** they are skipped there, since the fake `cargo` is a shell script. |

**Simplify:** matching the CLI's help text stays; the task asked for the help to be checked before any flag is used.
