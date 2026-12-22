# Status

One page: where the project stands now. The plan is `docs/ROADMAP.md`; the record of finished work is `docs/history/`.

**Milestone:** M1, local devnet (decision 0033). PRs 1 to 9 are merged, the last with #114 on 2026-12-16. Left:
- the nightly `m1_stall_recover` failure: the long-simulation job failed on `main` every night from 2026-12-17 to 12-21, each time at this scenario in the three logs still readable;
- byte-based queue limits;
- PR 10, the real-process run;
- the M1 tag.

**Next step:** finish `docs/ROADMAP.md` step 0 (dev setup), then step 1 (finish M1).

## Open pull requests

From `gh`, 2026-12-21, besides step 0's own two (#128, #129). These 13 form one stack, each based on the one above it, and all wait for the owner.

| PR | Branch | State |
| --- | --- | --- |
| #115 | `docs/m1-finish-m2-core-plan` | Plan for #116 to #127; one CI job failed (Ubuntu tests) |
| #116 | `m1/pr10a-loopback-test` | CI green |
| #117 | `m1/pr10b-send-speed` | CI green |
| #118 | `m1/pr10c-install` | CI green |
| #119 | `m1/pr10d-macos` | CI green |
| #120 | `m1/pr10e-cli-shell` | CI green |
| #121 | `m1/pr10f-guided` | CI green |
| #122 | `m2/pr1a-internet-devnet` | CI green |
| #123 | `m2/pr1b-port-mapping` | CI green |
| #124 | `m2/pr1c-wallet-move` | CI green |
| #125 | `m2/pr1d-faucet` | CI green |
| #126 | `m2/pr1e-validator-move` | CI green |
| #127 | `m2/pr1f-guide` | CI green; not yet tried on real hardware |

## Open findings

Full text: `docs/history/2026-12.md`, "Open findings".

| ID | Finding | Closes by |
| --- | --- | --- |
| F1 | A checksum failure in synced signer state is repaired as a torn write instead of stopping the node (decision 0004) | An upstream Commonware fix or our own, before M5; the signer guard in ROADMAP step 2 |
| O1 | Cloned or rolled-back signing state can double-sign (signer spec AR1–AR5) | The signer guard in ROADMAP step 2 narrows it; reassessed before M5 |
| F2 | No slashable evidence for forks across views (decision 0016) | The M3 staking spec, before M5 |
| F3 | Commonware's persisted MMR keeps old pins | **Closed** 2026-12-11: pruning at most once per period |
| F4 | Open files at full retention; the backup is raising the file limit at start | Built (`kestrel-node::limits`); confirmed by the real-process run |
| F5 | The state log was never pruned | **Closed** 2026-12-12 by #48 |
| F6 | A validator's memory grows while finalization stalls; target under 16 GB (decision 0037) | Before M2 if feasible, required before M5 |
| F7 | An archive index entry with a wrong size | **Closed** 2026-12-14 as an accepted residual |
| Store throughput | The store writer must stay under 50% of the view time; 49% measured on one consumer QLC SSD (decision 0042) | Measured on friends' machines in M2, again before M5 |

## Follow-ups

- `.github/workflows/nightly.yml`: the comment on `t9_votes_keep_flowing` names a STATUS section that is gone; the item is in ROADMAP step 2.
- CI does not run the tooling tests (`python3 -m unittest discover -s .claude/hooks`, and the same for `scripts`).
- CI has no check that node builds, release and joint debug, leave out Commonware's `mocks` and `test-hedged-vote` (consensus spec H1).
- Owner: the tracking issue for `deny.toml`'s `paste` ignore, and the upstream issue for F6's O4.

## Questions for the owner

- KSTL supply and the staking reward rate (needed by M3).
- The fee floor and the account-creation fee in KSTL.
- Launch committee: 7 validators proposed.
- Whether accounts can require a payment reference.
- Fee payer and multisig: M3 or later?
- Funding for the independent review before the public testnet (M5).
- How the M3 staking spec keeps epochs at about one day when block intervals vary.
- Whether the runtime's retention rule should also keep b within `SPAN_MAX`.

## Production line count

About 18,900 lines of Rust in `crates/*/src` at `6987956`, without tests, comments and blank lines.
