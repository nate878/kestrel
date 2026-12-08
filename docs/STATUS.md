# Status

**Milestone:** M0. Repository setup, then the two upfront specs.

**Next step:** Spec: signer. Run `prompts/02-spec-signer.md` in Claude Code.

## Done

- 2026-12-08: design approved (`docs/design/kestrel-3-testnet-plan.md`) after reviews by Codex (twice), Gemini and ChatGPT (twice). The final verdict was GO for specs and spikes.
- 2026-12-08: repository setup (branch `setup/workspace`): the Cargo workspace with nine empty crates, Rust 1.100.1 and edition 2024, cargo-fuzz layout, cargo-deny, cargo-audit and cargo-vet, CI on Linux and Windows, a nightly placeholder, MIT OR Apache-2.0. Commonware v2026.11.0 (`2a4fd93`) recorded in `docs/spec/consensus.md`; crates get it when they first use it. A transport hard rule was added to `CLAUDE.md`.
- 2026-12-08: guards and lints (branch `fix/guards-and-lints`): `guard_bash.py` checks each `git push` by its refspec destination, so "main" later on the line no longer blocks a push (smoke tests: `python3 -m unittest discover -s .claude/hooks`). Workspace Clippy lints deny `unwrap_used`, `expect_used` and `panic`; `clippy.toml` allows unwrap and expect in tests.
- 2026-12-08: merge policy (`CLAUDE.md`, kestrel-dev skill): only pull requests limited to non-spec docs, READMEs, `prompts/` and the CLI's output style are auto-merged; everything else, and any mix, waits for the owner. Project plugins enabled in `.claude/settings.json`.

## Up next, in order

1. Spec: signer restore, key rotation and coordinated restart (`docs/spec/signer.md`).
2. Spec: how a wallet authenticates the next validator set and judges freshness (`docs/spec/wallet-trust.md`).
3. Spikes S1–S5, as listed in the design's Build plan.

## Reminders

- In the first pull request that adds tests, remove `--no-tests=warn` from the nextest step in `.github/workflows/ci.yml`.

## Open questions for the owner

- KSTL supply and the staking reward rate (needed by M3).
- The fee floor and the account-creation fee in KSTL.
- Launch committee: 7 validators proposed.
- Whether accounts can require a payment reference.
- Fee payer and multisig: M3 or later?
- Funding for the independent review before the public testnet (M5).

## Production line count

0, reported at the end of each milestone.
