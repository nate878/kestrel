## What changed and why
<!-- Two or three sentences. One concern per pull request. -->

## Spec
<!-- The spec section(s) this implements, e.g. docs/spec/signer.md R4–R7. "None" only for tooling or docs. -->

## Safety-relevant?
<!-- Yes or no. If yes: which invariant from CLAUDE.md is involved, and how this keeps it. -->

## Tests run
<!-- The exact commands and their results, for example: cargo nextest run -p kestrel-signer: 41 passed. -->

## Risks and follow-ups
<!-- What could go wrong, what is deliberately left for later, and any open question. -->

## Checklist
- [ ] The spec, crate README and crate CLAUDE.md match the code
- [ ] There is a failing-first test for every bug fix and every safety rule touched
- [ ] Clippy is clean and the tests of the changed crates pass
- [ ] No secrets, keys, journals, wallets or node data are included
- [ ] docs/STATUS.md is updated
