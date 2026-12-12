# 0028: S5 split around M1

Date: 2026-12-12
Status: accepted

## Context
The design runs all five spikes before M1. S1 part 1, S2 and most of S4 are done; S3 waits on a Commonware release. Most of S5 needs a running node to test against.

## Decision
After S4 (PRs 4c3, 4d and 5), only S5's flush-latency and power-loss checks run before M1: a crash at every flush point never double-votes, and a whole-committee power loss and simultaneous restart end safely. M1 then starts. The rest of S5 (lying-drive tests, NAT detection, the one-machine-per-key check, Windows host sleep and wake under WSL2, filesystem rollback) runs once M1's devnet runs (owner, 2026-12-12).

## Alternatives considered
- All of S5 before M1, as designed: delays M1 for checks that need a real node anyway.

## Consequences
M1 starts sooner. The checks that guard votes against crashes and power loss still come first. Open for the owner: whether the rest of S5 must pass before M2, which runs on friends' machines.
