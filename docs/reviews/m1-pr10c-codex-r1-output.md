# M1 PR 10c: Codex round 1 output (verbatim)

**Verdict: Reject.** The installer reports success even though zsh skips the generated completion file. Its completion writes can also truncate unrelated files, and privileged cleanup can act on a different directory entry from the one the user approved.

I reviewed the requested commit range against `CLAUDE.md`, P-11, and handshake B1. The pinned Commonware source confirms ephemeral X25519 in SAKE and the default IP check in `lookup`. The installer selects the intended build features, and the diff leaves the chain safety paths untouched. B1’s non-loopback devnet allowance is a pre-existing implementation gap. Both builds still reject non-loopback peers in [net.rs](/home/nate/kestrel-wt/review/crates/node/src/net.rs:132), and the plan schedules that support for M2-1a.

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | [install.sh:105](/home/nate/kestrel-wt/review/scripts/install.sh:105) | Cleanup can delete a different entry from the one approved. | The script resolves the candidate before prompting, then runs `rm` on the original PATH-derived name, potentially with `sudo`. A parent symlink can change while the prompt is open. | Remove implicit `sudo` from PATH cleanup. Prompt for the canonical parent plus the actual entry name, and recheck the entry after confirmation. |
| High | [install.sh:116](/home/nate/kestrel-wt/review/scripts/install.sh:116) | Completion writes can truncate unrelated files or destroy a working completion on failure. | The shell opens both destinations with `>` before running the generator. It follows existing symlinks and truncates their targets. A failed generator or full disk can leave partial output. | Generate into temporary files in the destination directories and rename only after successful generation. Refuse directory destinations. |
| High | [main.rs:125](/home/nate/kestrel-wt/review/crates/cli/src/main.rs:125) | zsh ignores the installed completion. | The label precedes `clap_complete`’s `#compdef kestrel`. `compinit` checks only the first line. [zsh manual](https://zsh.sourceforge.io/Doc/Release/Completion-System.html#Autoloaded-files) | Keep `#compdef kestrel` first and put the label on line two. Update the README. |
| Medium | [install.sh:124](/home/nate/kestrel-wt/review/scripts/install.sh:124) | The generated `.zshrc` can interpret path characters as shell syntax. | `$data` is inserted directly into a double-quoted shell literal. A quote, dollar sign, backtick, or backslash in `HOME` or `XDG_DATA_HOME` can change the line’s meaning. | Emit a shell-quoted literal with `printf` and honor `ZDOTDIR`. |
| Medium | [install.sh:80](/home/nate/kestrel-wt/review/scripts/install.sh:80) | A successful build can install a stale binary, including the wrong feature variant. | Cargo runs from the checkout, then the script resolves a relative `CARGO_TARGET_DIR` from the caller’s directory. The lookup also ignores Cargo’s configured target directory. [Cargo configuration](https://doc.rust-lang.org/cargo/reference/config.html#buildtarget-dir) | Use the executable path Cargo reports for this build. |
| Medium | [install.sh:85](/home/nate/kestrel-wt/review/scripts/install.sh:85) | An interrupted update can leave no usable installed binary. | The binary is copied directly to its final path. An existing directory named `kestrel` can also receive a nested copy before the script prints success. [GNU `install` manual](https://www.gnu.org/software/coreutils/manual/html_node/install-invocation.html) | Stage beside the target, reject directory destinations, and rename after a successful copy. |
| Medium | [install.sh:95](/home/nate/kestrel-wt/review/scripts/install.sh:95) | PATH enumeration misses entries P-11 says to list. | Empty components are skipped, unquoted expansion permits globbing, and deduplication by resolved target hides distinct symlink entries. | Split PATH literally, treat empty components as `.`, and deduplicate by directory entry. |
| Medium | [install.sh:130](/home/nate/kestrel-wt/review/scripts/install.sh:130) | The macOS Bash instructions fail for stock Bash 3.2. | The installed file needs a loader, and `bash-completion@2` requires Bash 4.2+ and startup setup. [Homebrew formula](https://formulae.brew.sh/formula/bash-completion%402.html) | Provide a direct `source` instruction for the generated file. |

**Missing tests**

- Start a fresh zsh and stock macOS Bash 3.2 and verify `kestrel` completion is registered.
- Exercise cleanup with `y`, default No, `--yes`, no controlling terminal, PATH aliases, and a parent changed during the prompt.
- Check both build variants with a relative Cargo target directory. Inject interrupted writes and verify prior files and symlink targets survive.

**Anything to simplify**

- Deduplicating by canonical parent and entry name removes the need for recursive symlink resolution during cleanup.

Linux `bash -n`, `--help`, and `git diff --check` passed. End-to-end installation, Rust tests, ShellCheck, macOS Bash 3.2, BSD tool execution, and WSL2 are **unverified**.
