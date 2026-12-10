#!/usr/bin/env bash
# Consensus spec F2: run Commonware's own commonware-consensus test suite against the vendored,
# patched source, inside Commonware's git workspace at the pinned commit (the published crate
# drops the dev-dependencies its tests need). Tests a patch file excepts, one per line
# "Excepted-test: <exact test name>" in its header, are skipped; every other test must pass.
#
# Usage: scripts/vendor-upstream-tests.sh [commonware-checkout-dir]
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck source=/dev/null
. "$root/vendor/commonware-consensus.source"
vendored="$root/vendor/$NAME"
patches="$root/vendor/$NAME.patches"

cw=${1:-}
if [ -z "$cw" ]; then
    cw=$(mktemp -d)/commonware
    git clone --quiet --filter=blob:none https://github.com/commonwarexyz/monorepo.git "$cw"
fi
git -C "$cw" checkout --quiet "$GIT"
[ -z "$(git -C "$cw" status --porcelain -- consensus)" ] || { echo "vendor-upstream-tests: $cw/consensus has local changes" >&2; exit 1; }

# Swap in the vendored source; restore the checkout on exit.
trap 'git -C "$cw" checkout --quiet -- consensus && git -C "$cw" clean --quiet -fd -- consensus' EXIT
rsync -a --delete "$vendored/src/" "$cw/consensus/src/"

# One filter expression: nextest ORs separate -E flags, so the skips must be combined.
excepted=()
shopt -s nullglob
for patch in "$patches"/[0-9][0-9][0-9][0-9]-*.patch; do
    while IFS= read -r name; do
        excepted+=("test(=$name)")
        echo "vendor-upstream-tests: skipping $name ($(basename "$patch"))"
    done < <(sed -n 's/^Excepted-test: *//p' "$patch")
done
filter=()
if [ "${#excepted[@]}" -gt 0 ]; then
    joined=$(IFS='|'; echo "${excepted[*]}")
    filter=(-E "not ($joined)")
fi

cd "$cw"
cargo nextest run -p "$NAME" --locked --no-fail-fast "${filter[@]}"
