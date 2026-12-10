#!/usr/bin/env bash
# Consensus spec F1: vendor/commonware-consensus/ is the published crate, byte for byte,
# with the patch files in vendor/commonware-consensus.patches/ applied in numeric order,
# and the workspace builds it through [patch.crates-io]. Exits non-zero on any difference.
set -euo pipefail

root=$(cd "$(dirname "$0")/.." && pwd)
# shellcheck source=/dev/null
. "$root/vendor/commonware-consensus.source"
vendored="$root/vendor/$NAME"
patches="$root/vendor/$NAME.patches"

fail() { echo "vendor-check: $*" >&2; exit 1; }

work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT

# 1. The published crate, checked against the recorded digest and the crates.io index.
curl -sSfL -o "$work/crate.tar.gz" "https://static.crates.io/crates/$NAME/$NAME-$VERSION.crate"
digest=$(sha256sum "$work/crate.tar.gz" | cut -d' ' -f1)
[ "$digest" = "$SHA256" ] || fail "crate digest $digest, expected $SHA256"
prefix=$(printf '%s' "$NAME" | cut -c1-2)/$(printf '%s' "$NAME" | cut -c3-4)
index_cksum=$(curl -sSf "https://index.crates.io/$prefix/$NAME" | python3 -c '
import json, sys
version = sys.argv[1]
for line in sys.stdin:
    entry = json.loads(line)
    if entry["vers"] == version:
        print(entry["cksum"])
' "$VERSION")
[ "$index_cksum" = "$SHA256" ] || fail "crates.io index checksum '$index_cksum', expected $SHA256"

tar -xzf "$work/crate.tar.gz" -C "$work"
built="$work/$NAME-$VERSION"
vcs_sha=$(python3 -c 'import json, sys; print(json.load(open(sys.argv[1]))["git"]["sha1"])' "$built/.cargo_vcs_info.json")
[ "$vcs_sha" = "$GIT" ] || fail "crate was published from git $vcs_sha, expected $GIT"

# 2. Apply the patch files in numeric order.
shopt -s nullglob
patch_files=("$patches"/[0-9][0-9][0-9][0-9]-*.patch)
for patch in "${patch_files[@]}"; do
    (cd "$built" && git apply --unsafe-paths -p1 "$patch") || fail "patch $(basename "$patch") does not apply"
    echo "vendor-check: applied $(basename "$patch")"
done

# 3. The result must equal the vendored tree exactly (contents, names, hidden files).
diff -r --no-dereference "$built" "$vendored" >&2 || fail "vendor/$NAME differs from the published crate plus patches"

# 4. The workspace must build the vendored copy, not the registry crate.
cargo metadata --format-version 1 --locked --manifest-path "$root/Cargo.toml" | python3 -c '
import json, os, sys
name, version, vendored = sys.argv[1], sys.argv[2], sys.argv[3]
found = [p for p in json.load(sys.stdin)["packages"] if p["name"] == name]
assert len(found) == 1, f"expected one {name} package, found {len(found)}"
p = found[0]
assert p["version"] == version, f"{name} version {p['version']}, expected {version}"
assert p["source"] is None, f"{name} comes from {p['source']}, not vendor/"
assert os.path.dirname(p["manifest_path"]) == vendored, f"{name} manifest at {p['manifest_path']}"
' "$NAME" "$VERSION" "$vendored" || fail "the workspace does not build vendor/$NAME"

echo "vendor-check: vendor/$NAME = $NAME $VERSION (git $GIT) + ${#patch_files[@]} patch file(s)"
