"""PostToolUse hook: keep Rust formatting clean after every edit."""
import json
import os
import subprocess
import sys

path = json.load(sys.stdin).get("tool_input", {}).get("file_path", "") or ""
if not path.endswith(".rs"):
    sys.exit(0)
root = os.environ.get("CLAUDE_PROJECT_DIR", os.getcwd())
result = subprocess.run(["cargo", "fmt", "--all"], cwd=root, capture_output=True, text=True)
if result.returncode != 0:
    print("cargo fmt failed (probably a syntax error):\n" + result.stderr[-2000:], file=sys.stderr)
    sys.exit(2)
sys.exit(0)
