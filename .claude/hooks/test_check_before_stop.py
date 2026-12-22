"""Tests for check_before_stop.py. Run: python3 -m unittest discover -s .claude/hooks

Each test runs the hook in a scratch git repository, with a fake `cargo` first on PATH that
records its calls, runs the script `during` beside it if there is one, and fails while the file
`fail` exists there.
"""
import json
import os
import pathlib
import shutil
import subprocess
import sys
import tempfile
import unittest

HOOK = pathlib.Path(__file__).with_name("check_before_stop.py")
FAKE_CARGO = """#!/bin/sh
dir=$(dirname "$0")
echo "$@" >> "$dir/calls"
if [ -e "$dir/during" ]; then sh "$dir/during"; fi
test ! -e "$dir/fail"
"""
# Runs the script `listed` beside it right after the hook lists the changed and untracked files.
FAKE_GIT = """#!/bin/sh
dir=$(dirname "$0")
"{git}" "$@"
code=$?
case "$*" in "ls-files --others"*) if [ -e "$dir/listed" ]; then sh "$dir/listed"; fi ;; esac
exit $code
"""


@unittest.skipIf(os.name == "nt", "the fake cargo is a shell script")
class CheckBeforeStopTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = pathlib.Path(tmp.name, "repo")
        self.bin = pathlib.Path(tmp.name, "bin")
        self.source = self.repo / "crates" / "demo" / "src" / "lib.rs"
        self.source.parent.mkdir(parents=True)
        self.bin.mkdir()
        cargo = self.bin / "cargo"
        cargo.write_text(FAKE_CARGO)
        cargo.chmod(0o755)
        (self.repo / "crates" / "demo" / "Cargo.toml").write_text('[package]\nname = "demo"\n')
        self.source.write_text("// one\n")
        self.git("init", "-q")
        self.commit("first")

    def git(self, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid",
                        "-c", "commit.gpgsign=false", *args],
                       cwd=self.repo, check=True, capture_output=True)

    def commit(self, message):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)

    def stop(self, **payload):
        """Run the hook; return its exit code and whether it ran cargo."""
        calls = self.bin / "calls"
        calls.unlink(missing_ok=True)
        env = dict(os.environ, CLAUDE_PROJECT_DIR=str(self.repo),
                   PATH=f"{self.bin}{os.pathsep}{os.environ['PATH']}")
        code = subprocess.run([sys.executable, str(HOOK)], input=json.dumps(payload), env=env,
                              capture_output=True, text=True).returncode
        return code, calls.exists()

    def test_unchanged_tree_is_checked_once(self):
        self.source.write_text("// two\n")
        self.assertEqual(self.stop(), (0, True))
        self.assertEqual(self.stop(), (0, False))

    def test_tracked_change_is_checked_again(self):
        self.source.write_text("// two\n")
        self.stop()
        self.source.write_text("// three\n")
        self.assertEqual(self.stop(), (0, True))

    def test_untracked_contents_are_checked_again(self):
        extra = self.source.with_name("extra.rs")
        extra.write_text("// a\n")
        self.assertEqual(self.stop(), (0, True))
        self.assertEqual(self.stop(), (0, False))
        extra.write_text("// b\n")
        self.assertEqual(self.stop(), (0, True))

    def test_same_change_on_another_commit_is_checked_again(self):
        self.source.write_text("// two\n")
        self.stop()
        (self.repo / "other.txt").write_text("x\n")
        self.git("add", "other.txt")
        self.git("commit", "-q", "-m", "second", "--", "other.txt")
        self.assertEqual(self.stop(), (0, True))

    def test_failure_is_never_remembered(self):
        self.source.write_text("// two\n")
        (self.bin / "fail").touch()
        self.assertEqual(self.stop(), (2, True))
        self.assertEqual(self.stop(), (2, True))

    def test_failure_let_through_is_not_remembered(self):
        self.source.write_text("// two\n")
        (self.bin / "fail").touch()
        self.assertEqual(self.stop(stop_hook_active=True), (0, True))
        (self.bin / "fail").unlink()
        self.assertEqual(self.stop(), (0, True))

    def test_edit_during_the_checks_is_checked_again(self):
        self.source.write_text("// two\n")
        during = self.bin / "during"
        during.write_text(f"echo '// three' > '{self.source}'\n")
        self.assertEqual(self.stop(), (0, True))
        during.unlink()
        self.assertEqual(self.stop(), (0, True))

    @unittest.skipIf(hasattr(os, "geteuid") and os.geteuid() == 0, "root reads every file")
    def test_unreadable_file_still_runs_the_checks(self):
        self.source.write_text("// two\n")
        secret = self.repo / "unreadable"
        secret.touch()
        secret.chmod(0)
        self.assertEqual(self.stop(), (0, True))
        self.assertEqual(self.stop(), (0, True))
        (self.bin / "fail").touch()
        self.assertEqual(self.stop(), (2, True))

    def test_nested_repository_always_runs_the_checks(self):
        self.source.write_text("// two\n")
        nested = self.repo / "nested"
        nested.mkdir()
        subprocess.run(["git", "init", "-q"], cwd=nested, check=True)
        (nested / "a").write_text("a\n")
        self.assertEqual(self.stop(), (0, True))
        self.assertEqual(self.stop(), (0, True))

    def test_damaged_record_still_runs_the_checks(self):
        self.source.write_text("// two\n")
        (self.repo / ".git" / "kestrel-checks-passed").write_bytes(b"\xff")
        self.assertEqual(self.stop(), (0, True))
        self.assertEqual(self.stop(), (0, False))

    def test_crate_changed_after_the_listing_is_checked_next_time(self):
        self.source.write_text("// two\n")
        git = self.bin / "git"
        git.write_text(FAKE_GIT.format(git=shutil.which("git")))
        git.chmod(0o755)
        other = self.repo / "crates" / "other"
        listed = self.bin / "listed"
        listed.write_text(f"mkdir -p '{other}/src' && echo '// new' > '{other}/src/lib.rs' && "
                          f"echo 'name = \"other\"' > '{other}/Cargo.toml'\n")
        self.assertEqual(self.stop(), (0, True))
        self.assertNotIn("-p other", (self.bin / "calls").read_text())
        listed.unlink()
        self.assertEqual(self.stop(), (0, True))
        self.assertIn("-p other", (self.bin / "calls").read_text())

    def test_unwritable_record_does_not_fail_the_stop(self):
        self.source.write_text("// two\n")
        (self.repo / ".git" / "kestrel-checks-passed").mkdir()
        self.assertEqual(self.stop(), (0, True))

    def test_works_in_a_worktree(self):
        tree = self.repo.with_name("tree")
        self.git("worktree", "add", "-q", str(tree))
        self.repo = tree
        (tree / "crates" / "demo" / "src" / "lib.rs").write_text("// two\n")
        self.assertEqual(self.stop(), (0, True))
        self.assertEqual(self.stop(), (0, False))


if __name__ == "__main__":
    unittest.main()
