You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`; vendored patches are under `vendor/`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 1 of 3 (safety code: the genesis coding commitment, a consensus input every node must derive identically, and P5's vector).

**What this change is meant to do** (M1 PR 2e; plan `docs/superpowers/plans/2026-12-13-m1-pr2-ledger.md`, PR 2e; protocol spec, Block: Genesis, and P5):
- `kestrel_consensus::genesis`: `GENESIS_CODING`, `genesis_context::<B>(first_member)` and `genesis_commitment::<B>(genesis_digest, first_member)`, moved from the sim, which now uses them (one owner). The first member is the lowest key, since W1 admits only ascending keys.
- P5's full vector `crates/execution/vectors/protocol-genesis-full.json` and `genesis_vector_matches`: a 512-account genesis, its chain ID, the genesis header the store creates, its coding commitment, a valid first child with one transfer (hedged signature, so checked by certifying its stored bytes), one rejection per P5 item through `Store::create`, and a genesis block with a transaction refused by certification.

**Review** `git diff origin/m1/pr2d3-stall...HEAD` (or `origin/main...HEAD` once #68 merges).

## Check

1. **The commitment.** Does `genesis_commitment` give exactly what CW's coded marshal needs as its genesis floor (`config::Floor::Genesis`), and what the protocol spec states? Is the context's encoding and hash the one CW computes for a block's context (`hash_context`)? Is "the first member" unambiguous for every committee W1 admits?
2. **The sim's move.** Does the sim derive the same genesis block and commitment as before (`PayBlock::genesis`, `node.rs`'s `genesis`)?
3. **The vector.** Does it prove each P5 item, including the chain ID, the header, the commitment and the first child? Are the rejections each refused for the item they name? Is anything in it nondeterministic besides the documented signature?
4. **Tests and docs.** Compare protocol P5 and the Block section, the consensus README and STATUS with the code.
## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
