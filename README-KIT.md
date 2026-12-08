# Kestrel 3 starter kit

These files go at the root of the new Kestrel 3 repository. They give Claude Code everything it needs to work the Kestrel way, without a long instruction file.

| File | What it does |
| --- | --- |
| `CLAUDE.md` | Read every session: what Kestrel is, the hard rules, the repository map and the commands |
| `.claude/skills/kestrel-dev/SKILL.md` | The full workflow, loaded only for milestone work |
| `.claude/settings.json` + `.claude/hooks/` | Automatic guards (see below) |
| `crates/*/CLAUDE.md` | Extra rules, loaded only when working inside the signer, consensus or crypto crate |
| `docs/STATUS.md` | The one status page; shown to Claude at the start of every session |
| `docs/design/` | The approved design |
| `docs/decisions/` | Decision records |
| `docs/templates/` | Spec and decision templates |
| `.github/pull_request_template.md` | Every pull request fills this in |
| `prompts/` | Ready-to-paste prompts: task 1 (repo setup), task 2 (signer spec), task 3 (wallet trust spec), a general task template and the Codex review template |

## Install

1. Create a new **public** GitHub repository, for example `kestrel3`. Never reuse or touch `kestrel-pos`.
2. Copy everything in this kit into the repository root and commit it on a branch.
3. In Claude Code, install the plugins:
   - Rust code intelligence:
     - `rustup component add rust-analyzer`
     - `/plugin install rust-analyzer-lsp@claude-plugins-official`
   - Superpowers: follow its README. Usually `/plugin marketplace add obra/superpowers-marketplace`, then `/plugin install superpowers@superpowers-marketplace`.
   - Trail of Bits skills:
     - `/plugin marketplace add trailofbits/skills`
     - then install `constant-time-analysis`, `zeroize-audit` and `rust-review` from `/plugin`.
4. Install the tools the hooks and CI use: `cargo install cargo-nextest cargo-deny cargo-audit cargo-vet`.
5. **On Windows**, change `python3` to `python` in `.claude/settings.json` if `python3` is not on your PATH.
6. Paste `prompts/01-repo-setup.md` into Claude Code.

## The automatic guards (hooks)

| When | What happens |
| --- | --- |
| Session start | Claude sees the top of `docs/STATUS.md` |
| Before a write or edit | Blocked if the file looks like a key, wallet, signer journal, `.env` or node data, or contains a private key |
| Before a shell command | Blocked: force-push, pushing to `main`, a bare `git push`, `reset --hard`, `clean -f`, rebase, amend, deleting branches or tags |
| After editing Rust | `cargo fmt --all` runs |
| Before Claude says it is done | Clippy and the tests of the changed crates run, plus the simulation suite for consensus, signer, execution or node changes. On failure Claude is sent back once; a second failure is let through with a warning, so it can never loop. |

## How each milestone flows

1. Fill `prompts/milestone-task.md` (or use one of the numbered prompts) and paste it into a fresh Claude Code session.
2. Claude writes or updates the spec, then stops for review.
3. Paste the prepared `prompts/codex-review.md` into Codex with the files it lists.
4. Bring the findings back to Claude Code. It verifies each one, then fixes it or answers it.
5. Claude builds in small pull requests, and Codex reviews each diff.
6. You merge. Claude updates `docs/STATUS.md`.
