"""PreToolUse hook: refuse to write secrets or node data into the repository.

Exit code 2 blocks the tool call; stderr is shown to Claude.
"""
import json
import re
import sys

BLOCKED_PATHS = [
    r"(^|/)\.env($|\.)",
    r"\.(key|pem|p12|pfx|mnemonic|seed|journal|wallet)$",
    r"[^/]*wallet[^/]*\.json$",
    r"(^|/)(votestate|signer-state)[^/]*$",
    r"(^|/)[^/]*-data/",
]
BLOCKED_CONTENT = [
    r"-----BEGIN [A-Z ]*PRIVATE KEY-----",
    r"KESTREL_(SECRET|MNEMONIC|SEED)\s*=",
]

data = json.load(sys.stdin)
tool_input = data.get("tool_input", {})
path = (tool_input.get("file_path") or "").replace("\\", "/")
content = " ".join(
    str(tool_input.get(k, "")) for k in ("content", "new_string")
)
for edit in tool_input.get("edits", []) or []:
    content += " " + str(edit.get("new_string", ""))

for pattern in BLOCKED_PATHS:
    if re.search(pattern, path, re.IGNORECASE):
        print(f"Blocked: {path} looks like a key, wallet, journal or node data path. "
              "These must never be in the repository.", file=sys.stderr)
        sys.exit(2)
for pattern in BLOCKED_CONTENT:
    if re.search(pattern, content):
        print("Blocked: the content looks like a secret key or mnemonic. "
              "Use test keys derived from fixed public seeds in code instead.", file=sys.stderr)
        sys.exit(2)
sys.exit(0)
