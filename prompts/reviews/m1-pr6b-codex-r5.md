You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`; tokio in `~/.cargo/registry/src/*/tokio-1.54.1`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 5, the one round the owner allowed after the round-4 decisions. This is safety code. The owner treats any High as a stop.

**History:** round 4 rejected on a High: the walks CW keeps alive (O5) were woken, and read the store, after every writer request. The owner chose the root-cause fix: consensus Patch 7 (#87, merged into this branch; decision 0044) keeps at most 16 certification gates in marshal, so at most 16 deferred verifications, and their walks, stay alive. The decisions and fixes are in `prompts/reviews/m1-pr6b-codex-findings.md`, under "Owner, 2026-12-14 (morning)".
- **The writer's change signal is deleted** (`crates/node/src/store.rs`).
- **The walk polls again** (`crates/node/src/app.rs`, `certify`, `read_enough`, `next_or_recheck`): it looks at the store before each read and every 50 ms while marshal fetches or after its stream ends.
- **Round 4's Mediums and Low** are fixed as recorded.
- **One test case added:** a same-height cache fill after the stream ends.

**Settled; do not reopen:**
- no scheduling in front of the store (decision 0042);
- the leader's single execution;
- Patch 7 itself, which is reviewed in #87.

**Review** `git diff fbef3d8..HEAD -- crates sim docs/decisions/0042* docs/STATUS.md crates/*/README.md docs/superpowers`, where `fbef3d8` is the state round 4 reviewed, plus its findings. Skip the files #87 brings in (`vendor/`, `docs/spec/consensus.md`, `docs/decisions/0044*`, `docs/research/cw-dropped-verification-*`).

## Check
1. **The walk.**
   - Does it terminate, or stay pending, only when it should?
   - Can it miss a commit or a same-height cache fill, or read more than one block past what it needs?
   - Is a stopped store handled (`None` from `holds`)?
   - Can the `Missing` branch loop without progress faster than the poll?
2. **Bound.** With at most 16 live verifications, is the polling cost bounded? Is anything else in 6b left unbounded during a finality stall?
3. **The deletion.** Is anything left of the change signal: code, docs or tests?
4. **Docs:** decision 0042, the node and execution READMEs, the writer measurement's run line, the 6e plan step and STATUS.
5. **Tests.** Could each changed test fail? What is missing?

## Rules
- Verify against the repository files and the pinned sources. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output
Keep it under about 450 words.
1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
