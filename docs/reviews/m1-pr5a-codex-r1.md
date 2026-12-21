You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; the storage and runtime crates are in `~/.cargo/registry/src/*/commonware-{storage,runtime}-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3. This is safety code: key retirement and the signer record. The diff includes spec text and decision 0040 that the owner approved with the plan (#81).

**What this change is meant to do** (M1 PR 5a; plan `docs/superpowers/plans/2026-12-13-m1-pr5-signer.md`, PR 5a; signer spec Signer record, K5, K6 steps 1–3; decision 0040):
- **`kestrel_signer::Record<E>`:** the signer record on CW `Metadata`, partition `signer`, keys 1 (KEY) and 2 (BINDING).
  - **Strict decoding:** any other length or layout, any other key, `voted ∉ {0,1}`, `voted = 0` with a non-zero epoch, or a suite other than `0x0001` is `Error::Corrupt`.
- **`create` and `open`:** `create` is for provisioning only, and refuses a partition that holds a blob. `open` refuses a partition with no blob (`Missing`), because CW's `Metadata::init` would otherwise create one (D-2).
- **`retire` (K5):** removes KEY (writing BINDING = (c,0,0) if it is absent) and syncs, then syncs again so the older CW copy loses KEY too. On BINDING without KEY, it runs only the second sync.
- **`new_key` (K6 steps 1–3):** retires any key or finishes a retirement, draws 64 bytes from the runtime context (`TryCryptoRng`), and puts KEY and BINDING = (c,0,0) with one sync.

**Review** `git diff origin/main...HEAD`.

## Check

1. **Durability of retirement.**
   - Does K5 really leave KEY in neither CW copy, after an uninterrupted retirement, after a stop between the two syncs and a reopen, and after `new_key`? Check CW `metadata/storage.rs`'s sync: its skip when nothing is modified, and its rewrite and resize on shrink.
   - Can any path write a retired key back, or leave a state that K1 (5b) would read as a voting key?
2. **Strict decoding and open.**
   - Is every value the spec forbids refused?
   - Can a lost record open as empty?
   - Can `create` overwrite anything?
3. **K6.**
   - Is the new key always fresh?
   - Is a stop before its sync safe: no KEY without its BINDING, and the old key never back?
   - Is the RNG the runtime's?
4. **Errors and panics.** Is any `unwrap`, `expect`, `panic` or indexing panic reachable from disk input? Does `Closed` after a failed write behave?
5. **Secrets.** Is every copy Kestrel holds zeroized? Does `Debug` leak anything?
6. **Tests and docs.** Do the 14 tests prove the rules named, and can each fail? Do the spec text, decision 0040, network D2, the README and STATUS match the code?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
