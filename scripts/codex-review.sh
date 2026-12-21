#!/usr/bin/env bash
# Prepare a Codex review of this branch and, where the codex CLI can, run it.
#
#   scripts/codex-review.sh diff [--base <branch>] [spec pages...]   review `git diff <base>...HEAD`
#   scripts/codex-review.sh spec [--base <branch>] <spec pages...>   review the spec pages themselves
#
# The base is main unless given: for a stacked pull request, name the branch it merges into. The
# subjects of the commits since the base describe the change to Codex, in both modes.
#
# The input goes to target/codex-review/<branch>-r<n>/: CLAUDE.md, the spec pages, the diff (diff
# mode) and the filled prompts/codex-review.md as prompt.md. Codex's answer is saved as
# docs/reviews/<branch>-codex-r<n>-output.md, and n is one more than the last answer saved there.
set -euo pipefail

usage() {
    echo "usage: scripts/codex-review.sh diff [--base <branch>] [spec pages...]" >&2
    echo "       scripts/codex-review.sh spec [--base <branch>] <spec pages...>" >&2
    exit 2
}

mode="${1:-}"
[ $# -gt 0 ] && shift
base=main
if [ "${1:-}" = --base ]; then
    [ $# -ge 2 ] || usage
    base="$2"
    shift 2
fi
case "$mode" in
    diff) ;;
    spec) [ $# -gt 0 ] || usage ;;
    *) usage ;;
esac

cd "$(git rev-parse --show-toplevel)"
git rev-parse --quiet --verify --end-of-options "$base^{commit}" > /dev/null ||
    { echo "no such base branch: $base" >&2; exit 2; }
for page in "$@"; do
    case "$page" in
        /* | ../* | */../*) echo "give spec pages as paths from the repository root: $page" >&2; exit 2 ;;
    esac
    [ -f "$page" ] || { echo "no such spec page: $page" >&2; exit 2; }
done

branch="$(git symbolic-ref --quiet --short HEAD)" || { echo "check out a branch first" >&2; exit 2; }
name="${branch//\//-}"
round=1
while [ -e "docs/reviews/$name-codex-r$round-output.md" ]; do round=$((round + 1)); done
dir="target/codex-review/$name-r$round"
output="docs/reviews/$name-codex-r$round-output.md"

rm -rf "$dir"
mkdir -p "$dir" docs/reviews
cp CLAUDE.md "$dir/"
for page in "$@"; do
    mkdir -p "$dir/$(dirname "$page")"
    cp "$page" "$dir/$page"
done
if [ "$mode" = diff ]; then
    git diff "$base...HEAD" > "$dir/change.diff"
    [ -s "$dir/change.diff" ] || { echo "no changes against $base" >&2; exit 1; }
    [ -z "$(git status --porcelain)" ] || echo "warning: uncommitted changes are not in the review" >&2
fi

git log --reverse --format=%s --no-merges "$base..HEAD" > "$dir/subjects"
python3 -I - "$mode" "$base" "$dir" "$@" <<'PY'
import pathlib
import sys

mode, base, folder, *pages = sys.argv[1:]
folder = pathlib.Path(folder)
text = pathlib.Path("prompts/codex-review.md").read_text(encoding="utf-8")
text = text.split("\n---\n", 1)[1].lstrip()
subjects = (folder / "subjects").read_text(encoding="utf-8").splitlines()
other = "- diff mode:" if mode == "spec" else "- spec mode:"
text = "\n".join(line for line in text.splitlines() if not line.startswith(other)) + "\n"
for blank, value in {
    "[spec | diff]": mode,
    "[one or two sentences]": "; ".join(subjects) or "see the spec pages",
    "[paths]": ", ".join(f"`{page}`" for page in pages) or "none",
}.items():
    if blank not in text:
        sys.exit(f"prompts/codex-review.md no longer has the blank {blank}")
    text = text.replace(blank, value)
text = text.replace("git diff main...HEAD", f"git diff {base}...HEAD")
files = sorted(p for p in folder.rglob("*") if p.is_file() and p.name != "subjects")
text += "\n## Files\n\nThe attached files, from the repository root:\n\n"
text += "".join(f"- `{path}`\n" for path in files)
(folder / "prompt.md").write_text(text, encoding="utf-8")
PY
rm "$dir/subjects"

# Every flag used below is looked up in the installed version's help first.
codex_can_run() {
    command -v codex > /dev/null || return 1
    local help
    help="$(codex --help 2>&1)" || return 1
    grep -qE '^ +exec +.*non-interactively' <<< "$help" || return 1
    help="$(codex exec --help 2>&1)" || return 1
    grep -q -- '--sandbox' <<< "$help" && grep -q 'read-only' <<< "$help" &&
        grep -q -- '--output-last-message' <<< "$help" && grep -q 'read from stdin' <<< "$help"
}

if codex_can_run; then
    echo "Running Codex on $dir (round $round)..."
    if codex exec --sandbox read-only --output-last-message "$dir/output.md" - \
        < "$dir/prompt.md" > "$dir/run.log" 2>&1 && [ -s "$dir/output.md" ]; then
        cp "$dir/output.md" "$output"
        echo "Saved $output"
        exit 0
    fi
    echo "Codex did not finish; its log is $dir/run.log" >&2
else
    echo "The codex CLI is missing, or its help does not show the non-interactive mode and flags used here." >&2
fi
echo "Input folder: $dir"
echo "Paste its prompt.md into Codex, attach the files that prompt lists, and save the answer as $output"
