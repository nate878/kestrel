# Status

One page: where the project stands now. The plan is `docs/ROADMAP.md`; the record of finished work is `docs/history/`.

**Milestone:** M1, local devnet (decision 0033). Every PR is merged, the last being PR 10's real-process run (#134). Left: the M1 tag.

**Next step:** tag M1 on the `main` commit of the next green scheduled nightly that includes #134, and report the production line count. Meanwhile decision 0060's two follow-ups, each its own draft PR: the simulated first-send load, and the count of disk syncs.

## Open pull requests

None. The last merged, #134, ran real validators at n = 7 and 13 on emulated home links. CPU, memory and upload are far inside 4 cores, 8 GB and 50 Mbps for plain transfers. The payment bar is met with files in RAM. On a consumer QLC drive at its best it is just met at n = 7 (450 to 496 ms) and missed at n = 13 (679 to 846 ms); in the drive's slow state it is missed, and the chain commits only 80 to 90 transfers a second. Its first emulated-drive figures were wrong and are corrected in `docs/history/2026-12.md`.

## Landed ahead of the roadmap

Merged on 2026-12-21; details in `docs/history/2026-12.md`, "After Dec 16".

| PR | What landed |
| --- | --- |
| #115 | The plan for the rest |
| #116 to #121 | M1 PR 10a to 10f: loopback test fix, faster `send`, `scripts/install.sh`, macOS CI, new CLI help and home screen, guided commands |
| #122 | M2-1a: a devnet on internet addresses (`devnet init --host`) |
| #123 | M2-1b: port mapping and `kestrel node check` |
| #124 | M2-1c: moving a wallet's devnet access |
| #125 | M2-1d: `kestrel faucet` |
| #126 | M2-1e: moving a never-started validator (devnet only) |
| #127 | M2-1f: the PC and MacBook guide, `docs/devnet-internet.md`. **Not yet run on real hardware** |

## Open findings

Full text: `docs/history/2026-12.md`, "Open findings".

| ID | Finding | Closes by |
| --- | --- | --- |
| F1 | A checksum failure in synced signer state is repaired as a torn write instead of stopping the node (decision 0004) | An upstream Commonware fix or our own, before M5; the signer guard in ROADMAP step 2 |
| O1 | Cloned or rolled-back signing state can double-sign (signer spec AR1–AR5); on devnets, a moved validator's archive imported twice is one more way (decision 0054) | The signer guard in ROADMAP step 2 narrows it; reassessed before M5 |
| F2 | No slashable evidence for forks across views (decision 0016) | The M3 staking spec, before M5 |
| F3 | Commonware's persisted MMR keeps old pins | **Closed** 2026-12-11: pruning at most once per period |
| F4 | Open files at full retention; the backup is raising the file limit at start | Built (`kestrel-node::limits`). 125 at most after 15 minutes of real load (#134); full retention not yet run |
| F5 | The state log was never pruned | **Closed** 2026-12-12 by #48 |
| F6 | A validator's memory grows while finalization stalls; target under 16 GB (decision 0037) | Before M2 if feasible, required before M5 |
| F7 | An archive index entry with a wrong size | **Closed** 2026-12-14 as an accepted residual |
| Store throughput | The store writer must stay under 50% of the view time; 49% measured on one consumer QLC SSD (decision 0042) | Measured on friends' machines in M2, again before M5 |

## Nightly long simulations

- **Shortened (owner, 2026-12-22):** the nine loaded 13-validator long runs (`t10_t11_n13_long_*`, `t10_t11_extra_n13_long_*`) measure 200 simulated seconds each, was 300, to fit a 16 GB machine. That loses 15 of the 50 simulated minutes these ten runs measured; the idle run stays at 300 s. In the one-third cut, the cut lasts 67 s, was 100 s.
- **Local-only runs:** `m1_rebuild_depth_thirty_minutes`, about 15.2 GiB at its peak and 10 minutes on the development machine. Run it by hand: `cargo nextest run -p kestrel-sim --run-ignored only -E 'test(m1_rebuild_depth_thirty_minutes)'`. Its memory grows with the stall as expected: Simplex keeps every view above the last finalization (F6) and releases them once finalization resumes; the rest is the simulated disks and the tests' own record of certificates. Its 3-minute version runs on every pull request.

## Follow-ups

- The simulated "half first sends" load stops making first sends at the first resend, about 12 s in: `sim/src/load.rs` waits for the oldest funded account, and a resend can replace that account's funding. `t10_t11_extra_n13_long_first_sends` has so measured mostly plain transfers. Its own PR, then a bar proposed from the new figures (decision 0060, D-2).
- Disk writes (decision 0060, D-1): measured in `docs/research/disk-syncs-per-block.md`. A block takes 32 durable operations, and a payment mostly waits for the store's 12 in a row, under its lock. The owner chooses what to build (Questions).
- Sync serving: p99 was 86, 98, 204 and 282 ms over four short runs on the emulated consumer drive, against 187.5 ms. The tool left out part of the disk time, so the real figures may be higher. The limit stays for M2; measure again after the disk-write work (decision 0061).
- `kestrel node start` cannot sync a validator that lost its stores; only the measuring tool can. M2 needs it (ROADMAP step 2). Several 30-minute starts are acceptable there (decision 0060, D-3).
- Design: the estimates of about 0.4 s for a payment are below the simulated p50, 0.44 s at 7 validators and 0.54 s at 13 (decision 0058).
- CI does not run the tooling tests (`python3 -m unittest discover -s .claude/hooks`, and the same for `scripts`).
- CI has no check that node builds, release and joint debug, leave out Commonware's `mocks` and `test-hedged-vote` (consensus spec H1).
- Owner: file `docs/research/cw-channel-frame-limit-issue.md` with Commonware (a size limit per channel; decision 0057).
- Network spec: Definitions gives the ingress network's `max_peers` as 4 where C2 counts 5, and the failure table says any malformed consensus frame blocks its sender, against T6 (found in #131's review).
- Owner: the tracking issue for `deny.toml`'s `paste` ignore, and the upstream issue for F6's O4.

## Questions for the owner

- Disk writes: build change 1 of `docs/research/disk-syncs-per-block.md` (the next write-ahead log file made ahead of time) on its own, then measure and decide on change 2? On the emulated drive at its best, change 1 takes the payment p99 from about 11 s to 1 s at n = 7 and 2 s at n = 13, and the p50 to about 440 and 595 ms (bars 500 and 600). No allowed change rescues the drive's slow state. Needs a storage spec change. Build nothing before the owner answers.
- KSTL supply and the staking reward rate (needed by M3).
- The fee floor and the account-creation fee in KSTL.
- Launch committee: 7 validators proposed.
- Whether accounts can require a payment reference.
- Fee payer and multisig: M3 or later?
- Funding for the independent review before the public testnet (M5).
- How the M3 staking spec keeps epochs at about one day when block intervals vary.
- Whether the runtime's retention rule should also keep b within `SPAN_MAX`.
- Whether the pause after a finality stall is acceptable. In `m1_stall_recover` (seed 0x2d3) nothing new finalized for about 11 s after a 2-minute stall: the first finalization covers the whole stall, and execution AP5 keeps members from proposing and verifying until their stores are within 64 blocks of it, at about 38 ms a commit. The longer the stall, the longer the pause. No check judges it.

## Production line count

About 21,300 lines of Rust in `crates/*/src` at `533c093`, without tests, comments and blank lines.
