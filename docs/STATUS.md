# Status

**Milestone:** M0. Repository setup, then the two upfront specs.

**Next step:** run `prompts/01-repo-setup.md` in Claude Code.

## Done

- 2026-12-08: design approved (`docs/design/kestrel-3-testnet-plan.md`) after reviews by Codex (twice), Gemini and ChatGPT (twice). The final verdict was GO for specs and spikes.

## Up next, in order

1. Repository setup: the workspace skeleton, CI on Linux and Windows, and these docs.
2. Spec: signer restore, key rotation and coordinated restart (`docs/spec/signer.md`).
3. Spec: how a wallet authenticates the next validator set and judges freshness (`docs/spec/wallet-trust.md`).
4. Spikes S1–S5, as listed in the design's Build plan.

## Open questions for the owner

- KSTL supply and the staking reward rate (needed by M3).
- The fee floor and the account-creation fee in KSTL.
- Launch committee: 7 validators proposed.
- Whether accounts can require a payment reference.
- Fee payer and multisig: M3 or later?
- Funding for the independent review before the public testnet (M5).

## Production line count

0, reported at the end of each milestone.
