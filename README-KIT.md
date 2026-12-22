# Kestrel starter kit

These files go at the root of the new Kestrel repository. They give Claude Code everything it needs to work the Kestrel way, without a long instruction file.

| File | What it does |
| --- | --- |
| `CLAUDE.md` | Read every session: what Kestrel is, the hard rules, the repository map and the commands |
| `.claude/skills/kestrel-dev/SKILL.md` | The full workflow, loaded only for milestone work |
| `.claude/settings.json` + `.claude/hooks/` | Automatic guards (see below) |
| `.claude/agents/reviewer.md` | A read-only reviewer that checks each diff against its spec before Codex |
| `crates/*/CLAUDE.md` | Extra rules, loaded only when working inside the signer, consensus or crypto crate |
| `docs/STATUS.md` | The one-page dashboard; shown to Claude at the start of every session |
| `docs/ROADMAP.md` | The order of work, one block per step |
| `docs/history/` | Finished work, one file per month; read only when a task needs it |
| `docs/reviews/` | Codex prompts, answers and findings |
| `docs/design/` | The approved design |
| `docs/decisions/` | Decision records |
| `docs/templates/` | Spec and decision templates |
| `.github/pull_request_template.md` | Every pull request fills this in |
| `scripts/codex-review.sh` | Gathers the input for a Codex review, and runs Codex if its CLI is installed |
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
| Session start | Claude sees `docs/STATUS.md` in full |
| Before a write or edit | Blocked if the file looks like a key, wallet, signer journal, `.env` or node data, or contains a private key |
| Before a shell command | Blocked: force-push, pushing to `main`, a bare `git push`, `reset --hard`, `clean -f`, rebase, amend, deleting branches or tags |
| After editing Rust | `cargo fmt --all` runs |
| Before Claude says it is done | Clippy and the tests of the changed crates run, plus the simulation suite for consensus, signer, execution or node changes. On failure Claude is sent back once; a second failure is let through with a warning, so it can never loop. After a pass, nothing runs again until a file or commit changes. |

## How each milestone flows

1. Fill `prompts/milestone-task.md` (or use one of the numbered prompts) and paste it into a fresh Claude Code session.
2. Claude writes or updates the spec, then stops for review.
3. Claude runs `scripts/codex-review.sh`. Without the Codex CLI, it prints a folder for you to paste into Codex.
4. Claude verifies each finding, then fixes it or answers it. If you ran Codex yourself, bring the findings back first.
5. Claude builds in small pull requests. The reviewer agent checks each diff, then Codex reviews it.
6. You merge. Claude updates `docs/STATUS.md`.
