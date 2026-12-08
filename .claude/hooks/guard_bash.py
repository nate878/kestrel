"""PreToolUse hook: block destructive git commands and pushes to main.

Exit code 2 blocks the command; stderr is shown to Claude.
"""
import json
import re
import sys

BLOCKED = [
    (r"git\s+push\b.*(--force|-f\b|--force-with-lease)", "force-push"),
    (r"git\s+push\b.*\b(main|master)\b", "push to main"),
    (r"git\s+push\b(?!.*\S+\s+\S+)", "push without an explicit branch"),
    (r"git\s+reset\s+--hard", "git reset --hard"),
    (r"git\s+clean\s+-[a-z]*f", "git clean -f"),
    (r"git\s+rebase\b", "rebase (history is never rewritten)"),
    (r"git\s+commit\b.*--amend", "amending a commit"),
    (r"git\s+(branch\s+-D|tag\s+-d)", "deleting branches or tags"),
]

command = json.load(sys.stdin).get("tool_input", {}).get("command", "")
for pattern, what in BLOCKED:
    if re.search(pattern, command):
        print(f"Blocked: {what}. Kestrel never rewrites history or pushes to main; "
              "the owner merges pull requests.", file=sys.stderr)
        sys.exit(2)
sys.exit(0)
