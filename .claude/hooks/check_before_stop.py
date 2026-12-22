"""Stop hook: Claude cannot finish with failing Clippy or tests in the crates it changed.

Runs only the changed crates (plus the simulation suite when consensus, the signer,
storage or execution changed), never the full suite. Exit code 2 sends Claude back
to fix the failure; a second consecutive stop is allowed through with a warning so
the hook can never loop forever.

After a full pass it saves a hash of the working tree's state in the git directory, and
skips the checks while that state is unchanged. A changed toolchain, Cargo configuration or
git-ignored file does not count as a change, nor does an edit undone while the checks run.
"""
import hashlib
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


def tree_hash():
    """A hash of HEAD, `git diff HEAD` and every untracked file's name and contents.

    None if something cannot be read: then the checks run and no pass is saved.
    """
    def git(*args):
        return subprocess.run(["git", *args], cwd=root, capture_output=True, check=True).stdout

    digest = hashlib.sha256()

    def add(part):
        digest.update(len(part).to_bytes(8, "big") + part)

    try:
        add(git("rev-parse", "HEAD"))
        add(git("diff", "--binary", "--no-ext-diff", "--no-textconv", "HEAD"))
        for name in sorted(git("ls-files", "-z", "--others", "--exclude-standard").split(b"\0")):
            if name:
                path = os.path.join(os.fsencode(root), name)
                add(name)
                if os.path.islink(path):
                    add(os.readlink(path))
                elif os.path.isdir(path):
                    return None  # a nested repository, whose contents git does not list
                elif os.path.isfile(path):
                    contents = hashlib.sha256()
                    with open(path, "rb") as f:
                        while chunk := f.read(1 << 20):
                            contents.update(chunk)
                    add(contents.digest())
    except (OSError, subprocess.CalledProcessError):
        return None
    return digest.hexdigest().encode()


# Taken before the changed crates are listed, so a crate changed later is never counted as checked.
state = tree_hash()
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

# `--git-path` also resolves in a linked worktree, where `.git` is a file.
passed_file = os.path.join(root, run(["git", "rev-parse", "--git-path", "kestrel-checks-passed"]).stdout.strip())
try:
    with open(passed_file, "rb") as f:
        if f.read() == state:
            sys.exit(0)
except OSError:
    pass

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
# A file edited while the checks ran was not checked, so remember only an unchanged tree.
if state is not None and tree_hash() == state:
    try:
        with open(passed_file, "wb") as f:
            f.write(state)
    except OSError as e:
        print(f"The checks passed, but the pass was not saved: {e}", file=sys.stderr)
sys.exit(0)
