# M1 PR 10c: Codex findings and responses

Round 1 of 1. Output: `m1-pr10c-codex-r1-output.md`. Verdict: reject, 3 Highs. All fixed; no further round (budget used).

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | Cleanup could remove a different entry from the one approved (a parent link changing during the prompt). | Yes. | **Fixed:** the prompt names the entry with its directory resolved; after the answer the entry is checked again (same resolved name, a file or link, not a directory) before `rm -f --`. `sudo` stays: the owner's old copy is in a root-owned `/usr/local/bin`. |
| 2 | High | Completion writes followed links and truncated in place; a failure left partial files. | Yes. | **Fixed:** `write_atomic` writes a temporary file beside the target and renames it; a directory target is refused. |
| 3 | High | zsh ignored the completion: the label came before `#compdef`. | Yes (zsh reads the first line for the tag). | **Fixed:** the label follows a `#compdef` line. Test `completion_scripts_keep_zsh_tag_first`. |
| 4 | Medium | `.zshrc` line could misparse unusual paths; `ZDOTDIR` ignored. | Yes. | **Fixed:** `printf %q`; `${ZDOTDIR:-$HOME}/.zshrc`. |
| 5 | Medium | A relative or configured target directory could install a stale binary. | Yes. | **Fixed:** the binary is the executable Cargo reports for this build (`--message-format=json-render-diagnostics`). |
| 6 | Medium | Direct copy to the final path; a directory named `kestrel`. | Yes. | **Fixed:** staged as `.kestrel.new` beside it and renamed; a directory is refused. |
| 7 | Medium | PATH enumeration skipped empty components, globbed, and deduplicated by target. | Yes. | **Fixed:** PATH split literally, an empty component is `.`, entries deduplicated by resolved entry; a link to the new binary is skipped. |
| 8 | Medium | macOS bash 3.2 instructions pointed at bash-completion@2 (needs bash 4.2). | Yes. | **Fixed:** bash users get the exact `. <file>` line for `~/.bash_profile`. |
