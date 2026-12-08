"""SessionStart hook: put the top of docs/STATUS.md in front of Claude."""
import os
import sys

root = os.environ.get("CLAUDE_PROJECT_DIR", os.getcwd())
path = os.path.join(root, "docs", "STATUS.md")
try:
    with open(path, encoding="utf-8") as f:
        lines = f.read().splitlines()[:40]
except OSError:
    sys.exit(0)
print("Current docs/STATUS.md (first 40 lines):")
print("\n".join(lines))
print("Use the kestrel-dev skill for milestone work.")
