"""PreToolUse hook: block destructive git commands and pushes to main.

Exit code 2 blocks the command; stderr is shown to Claude.

`git push` is checked per command segment (split on newlines, `;`, `&&`,
`||`, `|`, `&`), so a word like "main" later on the same line does not
count. A push is blocked when a refspec's destination is main or master, when
it forces (flag or `+refspec`), or when it does not name a remote and branch.
"""
import json
import os
import re
import shlex
import sys

PROTECTED = {"main", "master"}
SEPARATORS = {";", "&&", "||", "|", "&", "(", ")", ";;", "|&"}
# git global options that take a separate value: git -C dir push ...
GIT_OPTS_WITH_VALUE = {"-C", "-c", "--git-dir", "--work-tree", "--namespace"}
# git push options that take a separate value.
PUSH_OPTS_WITH_VALUE = {"-o", "--push-option", "--repo", "--receive-pack", "--exec"}
FORCE_FLAGS = {"-f", "--force", "--force-with-lease", "--force-if-includes"}

BLOCKED = [
    (r"git\s+reset\s+--hard", "git reset --hard"),
    (r"git\s+clean\s+-[a-z]*f", "git clean -f"),
    (r"git\s+rebase\b", "rebase (history is never rewritten)"),
    (r"git\s+commit\b.*--amend", "amending a commit"),
    (r"git\s+(branch\s+-D|tag\s+-d)", "deleting branches or tags"),
]


def tokens_of(line):
    """Shell tokens of one line. A line with unbalanced quotes (often text in a
    heredoc) is lexed again with its quotes removed, so a push in it is still
    seen."""
    def lex(text):
        lexer = shlex.shlex(text, posix=True, punctuation_chars=True)
        lexer.whitespace_split = True
        return list(lexer)
    try:
        return lex(line)
    except ValueError:
        return lex(re.sub(r"[\"'\\]", " ", line))


def segments(command):
    """Yield the token list of each simple command in `command`."""
    for line in command.splitlines():
        current = []
        for token in tokens_of(line):
            if token in SEPARATORS:
                if current:
                    yield current
                current = []
            else:
                current.append(token)
        if current:
            yield current


def push_args(tokens):
    """Return the arguments after `git ... push`, or None if not a push."""
    for i, token in enumerate(tokens):
        if os.path.basename(token) != "git":
            continue
        j = i + 1
        while j < len(tokens) and tokens[j].startswith("-"):
            j += 2 if tokens[j] in GIT_OPTS_WITH_VALUE else 1
        if j < len(tokens) and tokens[j] == "push":
            return tokens[j + 1:]
        return None
    return None


def destination(refspec):
    """The remote branch a refspec writes to: `src:dst` -> dst, `src` -> src."""
    dst = refspec.lstrip("+").rsplit(":", 1)[-1]
    return dst.removeprefix("refs/heads/")


def check_push(args):
    """Return why a push with these arguments is blocked, or None."""
    positional = []
    skip = False
    for arg in args:
        if skip:
            skip = False
            continue
        if arg in FORCE_FLAGS or arg.startswith("--force-with-lease="):
            return "force-push"
        if arg in PUSH_OPTS_WITH_VALUE:
            skip = True
        elif arg.startswith("-"):
            if re.fullmatch(r"-[a-zA-Z]*f[a-zA-Z]*", arg):
                return "force-push"
        else:
            positional.append(arg)
    refspecs = positional[1:]
    if any(r.startswith("+") for r in refspecs):
        return "force-push"
    if any(destination(r) in PROTECTED for r in refspecs):
        return "push to main"
    if not refspecs:
        return "push without an explicit branch"
    return None


def blocked_reason(command):
    for tokens in segments(command):
        args = push_args(tokens)
        if args is not None and (why := check_push(args)):
            return why
    for pattern, what in BLOCKED:
        if re.search(pattern, command):
            return what
    return None


def main():
    command = json.load(sys.stdin).get("tool_input", {}).get("command", "")
    why = blocked_reason(command)
    if why:
        print(f"Blocked: {why}. Kestrel never rewrites history or pushes to main; "
              "the owner merges pull requests.", file=sys.stderr)
        sys.exit(2)
    sys.exit(0)


if __name__ == "__main__":
    main()
