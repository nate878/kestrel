"""SessionStart hook: put docs/STATUS.md in front of Claude."""
import os
import sys

root = os.environ.get("CLAUDE_PROJECT_DIR", os.getcwd())
path = os.path.join(root, "docs", "STATUS.md")
try:
    with open(path, encoding="utf-8") as f:
        status = f.read()
except OSError:
    sys.exit(0)
print("Current docs/STATUS.md:")
print(status.rstrip("\n"))
print("Roadmap: docs/ROADMAP.md")
print("Use the kestrel-dev skill for milestone work.")
