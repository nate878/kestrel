# Task prompt template for Claude Code

Copy, fill in the brackets, and paste into a fresh Claude Code session in the repository.

---

Use the kestrel-dev skill.

**Task:** [one sentence, for example "Implement docs/spec/signer.md rules R1–R6"]
**Milestone:** [M-number]
**Spec:** [path and rule numbers; "write it first" if the spec does not exist yet]
**Why:** [one sentence on what this enables]

**Done when:**
- [concrete check, for example "the crash-injection test in sim/ never produces a double vote"]
- the tests of the changed crates pass and Clippy is clean
- the spec, the crate README and `docs/STATUS.md` are updated
- the pull request template is filled and a Codex review prompt is prepared from `prompts/codex-review.md`

**Constraints:** stay inside this task. If you find something that needs a spec change or owner decision, stop and tell me instead of working around it.
