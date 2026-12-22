# Kestrel

Kestrel is a post-quantum proof-of-stake payments chain for a small community.

- Validators run on home PCs.
- The CLI wallet verifies everything itself.
- The chain runs as a testnet for about a year before mainnet.

## Where the truth lives

- **Overview:** `docs/design/kestrel-testnet-plan.md`.
- **Exact behaviour:** `docs/spec/<subsystem>.md`. If the code disagrees with a spec, one of them has a bug. Fix it before moving on.
- **Why things are the way they are:** `docs/decisions/`, numbered records that are never rewritten. A later record supersedes an earlier one.

## Start every session

1. Read `docs/STATUS.md` and the current step's block in `docs/ROADMAP.md`. Read `docs/history/` only when a task needs it.
2. Read the spec for the area you will touch, plus that crate's `CLAUDE.md`.
3. For any milestone work, use the `kestrel-dev` skill. It holds the whole workflow.

## Scope

Deliver what was asked, at the scope intended. If the request looks wrong or a better approach exists, say so in a sentence and continue as asked. Anything out of scope goes to STATUS as a follow-up.

## Hard rules (never weaken; changing one needs a spec update and owner approval)

- **Quorum:** more than two-thirds of the epoch's frozen stake, with n ≥ 3f+1. Never adopt a protocol that needs n ≥ 5f+1.
- **Votes:** a validator's votes are durable in Commonware's vote journal before they leave the process. A restored or copied consensus key is retired, never reused.
  - Dated exception (owner, 2026-12-16; decision 0054): devnet builds and test keys only, a validator that has never started may be moved once to another machine (`kestrel devnet export <i>`, which marks the source `moved`), until bind after restart lands.
- **Finalizing:** finalize only a complete block that has been executed, validated and stored durably. A certified block reaches the write-ahead log before any state is published.
- **Signatures:** every consensus, transaction and network-identity signature is the RFC 10073 MLDSA44-Ed25519 composite, with chain ID, version and role in its context, and both halves must verify. The offline keys (validator authority, account recovery, and the owner's release and checkpoint keys) are standalone SLH-DSA-SHA2-128s, each under its own role in the context.
- **IDs:** transaction and vote IDs hash the message, never the signature bytes.
- **Transport:** validator links are always encrypted and authenticated, using the hybrid X25519 + ML-KEM-768 handshake with chain ID and version bound in. No plaintext or classical-only fallback.
  - Dated exception (owner, 2026-12-15 and 2026-12-16; decision 0054): devnets may use classical X25519 with the composite identity, until S3 lands. Devnet builds (the CLI's `devnet` feature), test keys only, may use it on any address; a release build refuses any non-loopback devnet address.
- **Crypto code:** one pinned verifier per scheme. No custom cryptography and no new math.
- **Execution is deterministic:** no floating point, no wall-clock time, and no hash-map iteration order in state.
- **Corruption stops the node.** It is never treated as missing data or as success.
- **Network input** never causes unbounded queues, retries or allocations.
- **Never commit** keys, mnemonics, signer journals, wallet files, node data directories or `.env` files.
- **Changes that need a spec update and owner approval first:** consensus, signing, wire format, storage format and economics.
- **Git:** never push to `main`, force-push or rewrite history. Small pull requests; merges are merge commits.
  - Auto-merge only a pull request that touches nothing but `docs/` (except `docs/design/`, `docs/spec/` and `docs/decisions/`), README files, `prompts/` and the CLI's output style: after opening it, run `gh pr merge <n> --auto --merge`.
  - Everything else waits for Codex review and the owner's merge, explicitly including `.claude/` (hooks, settings, skills), every `CLAUDE.md`, `.github/workflows/`, `deny.toml`, `supply-chain/`, `Cargo.toml`, `Cargo.lock`, `docs/design/`, `docs/spec/` and `docs/decisions/`.
  - A pull request that mixes both waits for the owner.

## Repository map

- `crates/crypto`: composite signatures, addresses, key derivation
- `crates/protocol`: wire formats and canonical encodings
- `crates/consensus`: Kestrel's Simplex patches and vote scheme
- `crates/execution`: ledger, fees, state root and storage
- `crates/signer`: signing rules and key rotation
- `crates/node`: validator and public-node runtime, sync
- `crates/wallet`: light-client verification and wallet keys
- `crates/cli`: the `kestrel` binary and its output style
- `sim/`: the one deterministic simulation suite
- `fuzz/`: fuzz targets for every wire format

Commonware is pinned at v2026.11.0 (`2a4fd93`). Every patch to it is listed in `docs/spec/consensus.md`.

## Commands

```bash
cargo fmt --all
cargo clippy -p <crate> --all-targets --locked -- -D warnings
cargo nextest run -p <crate>                   # only the crates you changed
cargo nextest run -p kestrel-sim               # also when consensus, signer, storage or execution changed
```

The full suite, fuzzing and long simulations run in CI. Do not rerun the full suite by hand.

## Code rules

- Files stay under about 500 lines.
- No trait or abstraction until there are two real implementations.
- Errors carry context.
- No `unwrap`, `expect` or `panic!` on any path reachable from network or disk input, in Kestrel's own code. A pinned Commonware panic stops the whole process, since no runtime catches task panics (owner, 2026-12-14; decision 0047).
- Spawn every task through Commonware's runtime (`Spawner`), never `tokio::spawn` directly, so that a task panic stops the process (storage spec Q7).
- No configuration option without a user who needs it.
- Each crate's README lists what it owns, its public interface and its invariants, and changes together with the code.

## Process rules (owner, 2026-12-12)

1. **Commonware first.** Before fixing a finding, check the pinned Commonware source: does it already handle this? Cite it, and use its mechanism. If Commonware has a real gap, a small patch beats Kestrel workaround rules.
2. **Delete before add.** Every fix reports the rules it adds and removes. Prefer fixes that remove rules. A fix that adds one says why deleting something could not work.
3. **Same spot twice means stop.** If two review rounds in a row find a High in the same area, stop patching, look for a simpler design and report to the owner.
4. **Round budgets:** safety code 3 review rounds, specs 2, measurement, docs and tests 1. Over budget, stop and report; run no more rounds.
5. **One owner per data.** Marshal owns blocks, and their durability, finalized or not. Kestrel's store owns state, history and receipts, and never re-checks marshal's block durability.
6. **Specs state Kestrel's rules only:** 1–2 lines each, plus the proving test. Commonware line citations go in decisions or review files, never in specs. A spec change over about 1,500 words needs the owner's OK first.
7. **Build, then test edge cases.** Once a spec's normal path has no High, implement it. Simulation tests find the crash and restart edge cases.

## Done means

- The changed crates' tests pass and Clippy is clean.
- The spec and the crate README match the code.
- `docs/STATUS.md` is updated.
- Nothing half-done is left uncommitted.
