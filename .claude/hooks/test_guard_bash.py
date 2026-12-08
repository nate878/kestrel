"""Smoke tests for guard_bash.py. Run: python3 -m unittest discover -s .claude/hooks"""
import json
import pathlib
import subprocess
import sys
import unittest

HOOK = pathlib.Path(__file__).with_name("guard_bash.py")


def run(command):
    payload = json.dumps({"tool_input": {"command": command}})
    return subprocess.run([sys.executable, str(HOOK)], input=payload,
                          capture_output=True, text=True).returncode


class GuardBashTest(unittest.TestCase):
    def assert_blocked(self, command):
        self.assertEqual(run(command), 2, command)

    def assert_allowed(self, command):
        self.assertEqual(run(command), 0, command)

    def test_push_to_main_blocked(self):
        for cmd in [
            "git push origin main",
            "git push origin master",
            "git push -u origin main",
            "git push origin HEAD:main",
            "git push origin fix/x:refs/heads/main",
            "git push origin :main",
            "git -C /repo push origin main",
            "git push origin fix/x && git push origin main",
        ]:
            self.assert_blocked(cmd)

    def test_main_later_on_line_allowed(self):
        for cmd in [
            "git push -u origin fix/guards-and-lints && gh pr create --base main",
            "git push origin fix/x; git log main..HEAD",
            "git push origin main-notes",
            "git push origin fix/main",
        ]:
            self.assert_allowed(cmd)

    def test_force_push_blocked(self):
        for cmd in [
            "git push --force origin fix/x",
            "git push -f origin fix/x",
            "git push -uf origin fix/x",
            "git push --force-with-lease=fix/x origin fix/x",
            "git push origin +fix/x",
        ]:
            self.assert_blocked(cmd)

    def test_unbalanced_quotes(self):
        self.assert_allowed("cat > notes.md <<'EOF'\nthe hook's `git push` check\nEOF")
        self.assert_blocked("git push origin main 'oops")

    def test_force_flag_elsewhere_allowed(self):
        self.assert_allowed("git push origin fix/x && rm -f scratch.txt")

    def test_push_without_branch_blocked(self):
        for cmd in ["git push", "git push origin", "git push && echo a b"]:
            self.assert_blocked(cmd)

    def test_history_rewrites_blocked(self):
        for cmd in [
            "git reset --hard HEAD~1",
            "git rebase main",
            "git commit --amend",
            "git branch -D fix/x",
            "git clean -fd",
        ]:
            self.assert_blocked(cmd)

    def test_ordinary_commands_allowed(self):
        for cmd in ["git status", "git checkout -b fix/x", "cargo fmt --all", ""]:
            self.assert_allowed(cmd)


if __name__ == "__main__":
    unittest.main()
