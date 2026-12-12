# Codex review: S4 PR 5, the measurements S4 reports (diff mode)

**Mode:** diff. Review `git diff s4/t13-sync...HEAD`. This PR is stacked on PR 4d (`s4/t13-sync`), which is under review separately.

**Spec:** `docs/spec/storage.md`: Measurements S4 reports (rules 1–5), the Limits table and the changelog. `docs/spec/wallet-trust.md`: Sizes, Committee record, Finalization, Checkpoint, State proof, Receipt proof and the Test plan's T1 row. `docs/decisions/0030-s4-measurements.md`. CW at `2a4fd93`.

**What changed:**
- `sim/src/measure/` holds the measurements, as ignored tests run by hand on CW's tokio runtime over real files. The nightly run excludes them.
  - `state.rs`: state proof sizes in both record shapes. At 10⁶ accounts, keys stored apart, it measures resident memory, disk use by partition, proof build time from a cold and a warm page cache, and the state log's growth per balance update. It restarts as built and again after pruning, each restart in a child process of the same test binary.
  - `t1.rs`: wallet-trust T1's bytes at 7, 19 and 20 members, from fixtures signed by a quorum and accepted by the wallet's weighted verifier, with a real SLH-DSA checkpoint.
  - `receipt.rs`: the kind-1 receipt proof at 7 days and at 2²² − 1 blocks.
- The results are in wallet-trust's Sizes table, the storage Limits table, `docs/STATUS.md` (with the new finding F5) and `sim/README.md`.

**Please check:**
1. **Do the numbers mean what the docs say?**
   - Is each proof the real wallet encoding, verified against the right root?
   - Is each T1 item the encoding the wallet would receive: the CW finalization with a 100-byte coding commitment, the committee record and HeaderV1 layouts, and the reply frame?
   - Does the fixture's vote message match consensus V2, so that the certificate check proves it?
   - Is anything counted twice or left out of T1's total against the Sizes row's list?
2. **Memory method.**
   - Does the child process isolate the restart from the build?
   - Are `VmHWM` resets and phase readings sound?
   - Does the dd `nocache` eviction make the "cold" proof and open numbers cold?
   - Are the claims about 8 against 16 GB and the Limits table supported?
3. **Coverage of the spec's rules.** Does each measurement rule have a test that measures exactly it? Does dropping 10⁷ leave rule 1 consistent? Is F5's description (growth per update, its daily projection, the restart times) accurate to what was measured?
4. **Safety of the tests.** Can a measurement run in CI or nightly by accident? Do they clean up their directories, including on a panic? Is any `unwrap` or `expect` reachable outside tests? (The crate is `#![cfg(test)]`.)

Answer with: a verdict (APPROVE, APPROVE WITH FIXES or REQUEST CHANGES), then findings, each with a severity (High, Medium, Low), the file and line, what is wrong, and a concrete fix. Mark which Mediums change behaviour.
