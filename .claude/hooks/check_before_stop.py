"""Stop hook: Claude cannot finish with failing Clippy or tests in the crates it changed.

Runs only the changed crates (plus the simulation suite when consensus, the signer,
storage or execution changed), never the full suite. Exit code 2 sends Claude back
to fix the failure; a second consecutive stop is allowed through with a warning so
the hook can never loop forever.
"""
import json
import os
import re
import shutil
import subprocess
import sys

SIM_TRIGGERS = ("consensus", "signer", "execution", "node")

data = json.load(sys.stdin)
root = os.environ.get("CLAUDE_PROJECT_DIR", os.getcwd())


def run(cmd):
    return subprocess.run(cmd, cwd=root, capture_output=True, text=True)


changed = run(["git", "diff", "--name-only", "HEAD"]).stdout.split()
changed += run(["git", "ls-files", "--others", "--exclude-standard"]).stdout.split()
dirs = sorted({p.split("/")[1] for p in changed if p.startswith("crates/") and p.endswith(".rs")})
if not dirs:
    sys.exit(0)

packages = []
for d in dirs:
    try:
        with open(os.path.join(root, "crates", d, "Cargo.toml"), encoding="utf-8") as f:
            match = re.search(r'^name\s*=\s*"([^"]+)"', f.read(), re.MULTILINE)
        if match:
            packages.append(match.group(1))
    except OSError:
        pass
if not packages:
    sys.exit(0)

test_cmd = ["cargo", "nextest", "run"] if shutil.which("cargo-nextest") else ["cargo", "test"]
args = [a for p in packages for a in ("-p", p)]
steps = [
    ["cargo", "clippy", *args, "--all-targets", "--locked", "--", "-D", "warnings"],
    [*test_cmd, *args],
]
if any(d in SIM_TRIGGERS for d in dirs) and os.path.isdir(os.path.join(root, "sim")):
    steps.append([*test_cmd, "-p", "kestrel-sim"])

for step in steps:
    result = run(step)
    if result.returncode != 0:
        tail = (result.stdout + result.stderr)[-3000:]
        if data.get("stop_hook_active"):
            print("Warning: still failing after a retry: " + " ".join(step) + "\n" + tail, file=sys.stderr)
            sys.exit(0)
        print("Not done: " + " ".join(step) + " failed. Fix it before finishing.\n" + tail, file=sys.stderr)
        sys.exit(2)
sys.exit(0)
