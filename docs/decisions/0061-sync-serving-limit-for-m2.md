# 0061: the sync serving limit stays for M2

Date: 2026-12-23
Status: accepted (owner, 2026-12-23, on #134)

## Context
Decision 0053 (D-2) lets a validator serve at most 4 sync requests at once. One peer can hold all 4 slots only while a serve lasts over 187.5 ms, and 0053 asks to revisit the bound if real serve times approach that. #134 first reported 98 ms at p99 on an emulated consumer drive. Three repeats gave 86, 204 and 282 ms; with files in RAM it was 70 and 76 ms. Waiting behind the store's disk writes is the likely cause, not proven.

## Decision
- **D-1: decision 0053's D-2 stays as it is for M2:** 4 serves at once, 187.5 ms.
- **D-2: serve times are measured again after the disk-write work** (decision 0060, D-1), over several runs with new accounts. If the p99 is still over 187.5 ms, the bound is revisited then.

## Alternatives considered
- Change the bound now: the likely cause is about to be worked on, and new numbers would rest on figures that vary threefold between runs.

## Consequences
- Until then one peer can hold a validator's 4 serving slots for a moment on a drive like this one. Other syncing nodes then ask another validator. No safety rule depends on it.
