---
name: kestrel-dev
description: The Kestrel development workflow. Use when starting, continuing or finishing any Kestrel milestone task, spec, pull request, bug fix or review response.
---

# Kestrel development workflow

Kestrel is built spec-first, in small reviewed steps, with lean tests and a careful usage budget.

## 1. Orient (every session)

1. Read `docs/STATUS.md`, the current step's block in `docs/ROADMAP.md`, and the spec pages for the task.
2. Read the `CLAUDE.md` and README of every crate you will touch.
3. State the task in one sentence, the spec section it implements, and what "done" means.

**Effort:** high is the default for all work; xhigh for signer, consensus, crypto, storage, execution, handshake, node and protocol work. Tell the owner if the task's effort looks wrong.

If the task changes consensus, signing, a wire format, a storage format or economics, and no approved spec section covers it, **stop and write or update the spec first**.

## 2. Spec work

- Start from `docs/templates/spec.md`.
- Every rule is numbered and testable.
- Every rule names the test, vector or model case that will prove it.
- Byte layouts are exact.
- Record why something is done in a new `docs/decisions/NNNN-title.md` (template in `docs/templates/decision.md`). Never edit an accepted decision; supersede it.
- When the spec is ready:
  - run `scripts/codex-review.sh spec [--base <base>] <spec pages>`, which fills `prompts/codex-review.md` for Codex in **spec mode**;
  - stop and tell the owner it is ready for review.
- Do not write code against an unapproved spec.

## 3. Plan

- Use `superpowers:writing-plans` for anything over about 100 lines of change.
- Split the work into pull requests: one concern each, aiming for about 400 lines of hand-written logic. Dependencies, generated files, lockfiles and pure moves don't count.
- Each pull request in the stack must build and pass on its own.

## 4. Build

- **Safety-critical code** (signer, consensus patches, crypto formats, storage and crash recovery, execution determinism): use `superpowers:test-driven-development`. Write the failing test first.
- **Every bug fix:** reproduce it with a failing test, then fix it. Use `superpowers:systematic-debugging` when the cause is unclear.
- **Everything else** (CLI, setup wizard, tooling): add a test only when a bug is found.
- **Tests:**
  - they live next to the code they test;
  - no home-made test frameworks;
  - every safety invariant has at least one reproducible case: a test vector, a model case or a regression test.
- **While working,** run only the affected crates:
  - `cargo nextest run -p <crate>` for the crates you changed;
  - also `-p kestrel-sim` if consensus, the signer, storage or execution changed.
- Never rerun the full suite by hand; CI does that.

## 5. Specialist checks (only when relevant)

| Change touches | Run |
| --- | --- |
| Crypto, signer or key handling | Trail of Bits `constant-time-analysis` and `zeroize-audit` |
| End of a major milestone | Trail of Bits `rust-review`, at most once per milestone because it is expensive |

## 6. Finish a pull request

1. Put the exact test and Clippy commands and their results in the PR body.
2. Update the spec, the crate README and the crate `CLAUDE.md` if behaviour or invariants changed.
3. Fill `.github/pull_request_template.md` completely.
4. Run the `reviewer` agent once on the diff. Save the diff with `mkdir -p target && git diff <base>...HEAD > target/review.diff`, where `<base>` is the branch the pull request merges into (`main`, or the pull request below it in a stack), and give the agent that path and the spec sections it touches. Fix or answer each finding.
5. Run the Codex review: `scripts/codex-review.sh diff [--base <base>] <spec pages>`, with the same base (default `main`). The input is the diff plus the spec pages it touches, never the whole repository. If the script only prints a folder, give the owner that path.
6. When findings come back, use `superpowers:receiving-code-review`:
   - verify each finding against the code and spec;
   - fix it with a test, or answer it in the pull request with evidence.
7. Use `superpowers:finishing-a-development-branch`. Merges are merge commits: no squash, no force-push.
   - Auto-merge only a pull request that touches nothing but `docs/` (except `docs/design/`, `docs/spec/` and `docs/decisions/`), README files, `prompts/` and the CLI's output style: after opening it, run `gh pr merge <n> --auto --merge`.
   - Everything else waits for Codex review and the owner's merge, explicitly including `.claude/` (hooks, settings, skills), every `CLAUDE.md`, `.github/workflows/`, `deny.toml`, `supply-chain/`, `Cargo.toml`, `Cargo.lock`, `docs/design/`, `docs/spec/` and `docs/decisions/`.
   - A pull request that mixes both waits for the owner.
8. Update `docs/STATUS.md`, the dashboard:
   - replace lines rather than append, 10 lines or fewer per pull request;
   - keep it to 150 lines or fewer, without worktree paths, build directories or test counts;
   - move done items to `docs/history/YYYY-MM.md`, 5 to 10 lines per merged pull request;
   - update the production line count at a milestone end.

## Usage budget

- Do one milestone task per session.
- Read only the files the task touches.
- Don't re-read whole specs once you have the relevant section.
- No subagents unless the owner asks. The one exception is the `reviewer` agent (section 6, step 4).
- Keep benchmark output and logs out of git; put a small results table in the pull request.

## Stop and ask the owner when

- a spec is ambiguous or contradicts itself;
- a fix would weaken a hard rule in the root `CLAUDE.md`;
- a dependency or upstream change is needed;
- a test fails for a reason you cannot explain after one focused debugging pass.
