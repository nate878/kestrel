# M1 PR 10, the real-process measurement: review findings and dispositions

Round budget: 1 (measurement), and one more allowed by the owner on 2026-12-23, limited to the fixes, and a last one on the same day, limited to round 2's fixes; all spent.

**Reviewer agent (first):** no High, six Medium, ten Low. The Mediums: block fetches were not zero (they happen while validators join), the drive check compared two versions of the load client, two claims were too strong (memory and upload with first sends), the `measure` feature did not imply `devnet`, and CI did not lint it. All are fixed or stated in the PR. Left: no unit test for the load client's stale timer.

**Codex round 1** (output `m1-pr10-real-process-codex-r1-output.md`): **reject**, two High, four Medium. All are in the measuring tools; none is in the shipped node. Codex has not seen the fixes.

| # | Severity | Finding | Disposition |
| --- | --- | --- | --- |
| 1 | High | `kestrel-measure` checked the `moved` marker only before holding the storage lock, so a node being exported could start. | **Fixed:** `run::refuse_moved`, called first inside the runtime by both programs. Test `a_moved_node_is_refused` covers the check, not the race. |
| 2 | High | A corrupt archive or receipt became a missing observation while the validator kept voting. | **Fixed:** it stops the node, as does a figure that cannot be written. No test injects the corruption. |
| 3 | Medium | `--times` could empty an existing file. | **Fixed:** it creates the file and refuses an existing one, after the devnet is checked. Test `send_times_never_replace_a_file`. |
| 4 | Medium | The committed rate came from the load's log: warm-up included, first sends left out. | **Fixed:** counted from the committed transactions inside the window. Every rate in the PR was recounted; the slow-drive ones changed from 184 and 192 to 164 and 202 a second. |
| 5 | Medium | A stopped load or missing heights could still give a result. | **Fixed:** a stopped load, a failed write or too short a window ends the run with an error, and blocks missing at a node are counted. |
| 6 | Medium | A funding sent again named another account, so an unfunded account could send. | **Fixed:** the same nonce always funds the same account. Test `a_funding_sent_again_keeps_its_account`. |

Not done: tests of `scripts/measure.py`'s summaries, and replacing `Figures.__new__` in `serving()`.

**Codex round 2** (output `m1-pr10-real-process-codex-r2-output.md`; `scripts/codex-review.sh`'s input for the fixes' commit alone, plus round 1's answer and this page, and a sentence limiting the scope to the six fixes): **reject**, no High, four Medium. Findings 1, 2 and 3 are fixed. All four are in the measuring tools; none is in the shipped node. **All four were then fixed** (owner, 2026-12-23), and round 3 judged the fixes.

| # | Finding | Checked against the code and the recorded runs |
| --- | --- | --- |
| 4 | When a validator commits several blocks between two looks (`blocks()`), only the last gets a commit time, so the rate leaves the others out. | True of the code. The validator the rate is counted at skipped no block in the runs behind the results table. |
| 5 | Missing observations are counted but do not fail a run, and the load is not checked again after a sync. | True of the code. In the 15- and 12-minute runs every validator saw every committed transfer in the figures. In some shorter runs a few of the last blocks are missing at some validators. |
| 4, 5 | A metrics file that cannot be written only prints a message, and the last second of the logs may not be flushed when they are read. | True of the code. No run's log has such a message. The rate can miss up to about a second of a window; payment times leave out the last 5 s already. |
| 6, new | The fix made the queue of funded accounts unbounded: `first_send` looks only at the oldest, so one funder that never commits holds up every first send while the queue grows. | True of the code. No recorded run shows it: first sends stayed at about half the transfers. |

**Codex round 3, the last** (output `m1-pr10-real-process-codex-r3-output.md`; the fixes' commit alone): **reject**, no High, nothing in the shipped node, two Medium, one Low. It gives no reason to revise a published figure, and marks whether the two races below ever touched one as unverified.

| # | Finding | Disposition |
| --- | --- | --- |
| 4 | Every committed block now gets a commit time. | **Fixed.** |
| 6 | A funder that never commits holds up no other, and the queue is bounded. | **Fixed.** Test `a_stuck_funder_blocks_no_other`. |
| 5, Medium | The end of the window: a block node 1 commits just before the close, but writes just after, can be in the rate and not in the payment times, or in neither. A missing first block of the window is not noticed. | **Open:** STATUS, Follow-ups. At most about one block's transfers at the edge of a window. |
| 4, 5, Medium | A transfer can commit before the load has written its send time, as the log is flushed once a batch. | **Open:** STATUS, Follow-ups. |
| Low | Python bytecode was in the commit. | **Fixed** before the push; `__pycache__/` is ignored. |

**Found while checking the fixes:** the sync serving times in the PR were too good (one run with first sends). See the PR.
