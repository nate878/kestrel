"""Tests for codex-review.sh. Run: python3 -m unittest discover -s scripts

Each test runs the script in a scratch git repository, with a fake `codex` first on PATH that
writes an answer and fails while the file `fail` exists beside it.
"""
import os
import pathlib
import subprocess
import tempfile
import unittest

SCRIPT = pathlib.Path(__file__).with_name("codex-review.sh")
TEMPLATE = SCRIPT.parent.parent / "prompts" / "codex-review.md"
FAKE_CODEX = """#!/bin/sh
case "$*" in
  --help) echo "  exec    Run Codex non-interactively"; exit ;;
  "exec --help") echo "--sandbox read-only --output-last-message; read from stdin"; exit ;;
esac
while [ $# -gt 0 ]; do
  if [ "$1" = --output-last-message ]; then echo "Verdict" > "$2"; fi
  shift
done
test ! -e "$(dirname "$0")/fail"
"""


@unittest.skipIf(os.name == "nt", "the script needs bash")
class CodexReviewTest(unittest.TestCase):
    def setUp(self):
        tmp = tempfile.TemporaryDirectory()
        self.addCleanup(tmp.cleanup)
        self.repo = pathlib.Path(tmp.name, "repo")
        self.bin = pathlib.Path(tmp.name, "bin")
        self.bin.mkdir()
        codex = self.bin / "codex"
        codex.write_text(FAKE_CODEX)
        codex.chmod(0o755)
        (self.repo / "prompts").mkdir(parents=True)
        (self.repo / "prompts" / "codex-review.md").write_text(TEMPLATE.read_text())
        (self.repo / "CLAUDE.md").write_text("rules\n")
        (self.repo / ".gitignore").write_text("target/\n")
        self.git("init", "-q", "-b", "main")
        self.commit("first")
        for branch in ("lower", "upper"):
            self.git("checkout", "-q", "-b", branch)
            (self.repo / branch).write_text("x\n")
            self.commit(f"{branch} change")
        self.input = self.repo / "target" / "codex-review" / "upper-r1"
        self.answer = self.repo / "docs" / "reviews" / "upper-codex-r1-output.md"

    def git(self, *args):
        subprocess.run(["git", "-c", "user.name=t", "-c", "user.email=t@example.invalid",
                        "-c", "commit.gpgsign=false", *args],
                       cwd=self.repo, check=True, capture_output=True)

    def commit(self, message):
        self.git("add", "-A")
        self.git("commit", "-q", "-m", message)

    def review(self, *args):
        env = dict(os.environ, PATH=f"{self.bin}{os.pathsep}{os.environ['PATH']}")
        return subprocess.run(["bash", str(SCRIPT), *args], cwd=self.repo, env=env,
                              capture_output=True, text=True).returncode

    def test_base_is_main_unless_given(self):
        self.assertEqual(self.review("diff"), 0)
        self.assertIn("b/lower", (self.input / "change.diff").read_text())
        self.answer.unlink()
        self.assertEqual(self.review("diff", "--base", "lower"), 0)
        self.assertNotIn("b/lower", (self.input / "change.diff").read_text())
        prompt = (self.input / "prompt.md").read_text()
        self.assertIn("git diff lower...HEAD", prompt)
        self.assertNotIn("lower change", prompt)

    def test_unknown_base_is_refused(self):
        self.assertEqual(self.review("diff", "--base", "nope"), 2)

    def test_failed_run_saves_no_answer_and_lists_only_inputs(self):
        (self.bin / "fail").touch()
        self.assertEqual(self.review("diff"), 0)
        self.assertEqual(self.review("diff"), 0)
        self.assertFalse(self.answer.exists())
        prompt = (self.input / "prompt.md").read_text()
        self.assertIn("change.diff", prompt)
        self.assertNotIn("run.log", prompt)
        self.assertNotIn("output.md", prompt)


if __name__ == "__main__":
    unittest.main()
