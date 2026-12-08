# Status

**Milestone:** M0. Repository setup, then the two upfront specs.

**Next step:** Codex spec review of `docs/spec/signer.md` (prompt in `prompts/reviews/signer-spec-codex.md`), then owner approval. After that, the wallet-trust spec (`prompts/03-spec-wallet-trust.md`).

## Done

- 2026-12-08: design approved (`docs/design/kestrel-3-testnet-plan.md`) after reviews by Codex (twice), Gemini and ChatGPT (twice). The final verdict was GO for specs and spikes.
- 2026-12-08: repository setup (branch `setup/workspace`): the Cargo workspace with nine empty crates, Rust 1.100.1 and edition 2024, cargo-fuzz layout, cargo-deny, cargo-audit and cargo-vet, CI on Linux and Windows, a nightly placeholder, MIT OR Apache-2.0. Commonware v2026.11.0 (`2a4fd93`) recorded in `docs/spec/consensus.md`; crates get it when they first use it. A transport hard rule was added to `CLAUDE.md`.
- 2026-12-08: guards and lints (branch `fix/guards-and-lints`): `guard_bash.py` checks each `git push` by its refspec destination, so "main" later on the line no longer blocks a push (smoke tests: `python3 -m unittest discover -s .claude/hooks`). Workspace Clippy lints deny `unwrap_used`, `expect_used` and `panic`; `clippy.toml` allows unwrap and expect in tests.
- 2026-12-08: merge policy (`CLAUDE.md`, kestrel-dev skill): only pull requests limited to non-spec docs, READMEs, `prompts/` and the CLI's output style are auto-merged; everything else, and any mix, waits for the owner. Project plugins enabled in `.claude/settings.json`.
- 2026-12-08: signer spec drafted (branch `spec/signer`): `docs/spec/signer.md`, decisions 0002–0007, requirements and an upstream issue draft in `docs/spec/consensus.md`. Owner decisions taken while drafting:
  - no proposer signature (the design's signing roles and slashing table were updated);
  - deterministic ML-DSA for votes;
  - no Commonware storage patch: single-section journal damage is accepted risk AR2;
  - one BINDING field in the signer record;
  - a never-reused key set;
  - no proof of possession;
  - no machine-ID binding;
  - no own-key double-vote signal before M3;
  - at a coordinated restart keys carry over and only retired keys rotate;
  - the chain ID is the genesis hash for every chain.

## Up next, in order

1. Signer spec: Codex review, then owner approval.
2. Spec: how a wallet authenticates the next validator set and judges freshness (`docs/spec/wallet-trust.md`).
3. Spikes S1–S5, as listed in the design's Build plan.

## Reminders

- In the first pull request that adds tests, remove `--no-tests=warn` from the nextest step in `.github/workflows/ci.yml`.
- Crypto spec: deterministic ML-DSA for votes, canonical-encoding rejection for both halves and public keys (`ed25519-consensus` alone accepts some non-canonical encodings), the signer spec's context layout, and suite `0x0001` (signer spec, Notes for other specs).
- Consensus spec (S1): equivocation judged by message, not encoding; check Commonware `config.rs:158-160` against it.
- Protocol spec: every chain's ID is `SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`; validators are identified by their 24-byte account hash.
- File the Commonware upstream issue drafted in `docs/spec/consensus.md` once the owner approves.

## Open questions for the owner

- KSTL supply and the staking reward rate (needed by M3).
- The fee floor and the account-creation fee in KSTL.
- Launch committee: 7 validators proposed.
- Whether accounts can require a payment reference.
- Fee payer and multisig: M3 or later?
- Funding for the independent review before the public testnet (M5).

## Production line count

0, reported at the end of each milestone.
