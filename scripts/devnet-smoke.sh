#!/usr/bin/env bash
# CI job `devnet_smoke` (network D3), n = 4, on real processes over loopback:
# 1. transfers finalize within 60 s of the start;
# 2. one node killed with kill -9 and restarted rejoins: within 60 s it commits past the
#    height the others had reached when it restarted;
# 3. the whole devnet stopped and started again resumes: within 60 s it commits past the
#    height it had stopped at.
# `KESTREL` names the binary (default target/release/kestrel). Exits non-zero on failure,
# after printing the logs' tails.
set -euo pipefail
export KESTREL=${KESTREL:-target/release/kestrel}
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
dir=$work/devnet
script=""
restarted=""

fail() {
  echo "::error::devnet_smoke: $*"
  for f in "$dir"/logs/*.log; do echo "== $f"; tail -n 20 "$f"; done
  exit 1
}
stop_devnet() {
  [ -z "$script" ] || { kill "$script" 2>/dev/null || true; wait "$script" 2>/dev/null || true; }
  [ -z "$restarted" ] || { kill "$restarted" 2>/dev/null || true; wait "$restarted" 2>/dev/null || true; }
  script="" restarted=""
}
trap 'stop_devnet; rm -rf "$work"' EXIT

# The last committed height node $1 reported (0 if none yet).
height() { { grep -o 'committed height [0-9]*' "$dir/logs/node-$1.log" 2>/dev/null || true; } | tail -n 1 | awk '{print $3+0}'; }
# The highest height any node reported.
highest() { local h=0 i; for i in 0 1 2 3; do h=$(( $(height "$i") > h ? $(height "$i") : h )); done; echo "$h"; }
# The load's last committed-transfer count (0 if none yet).
committed() { { grep -o 'load: [0-9]* transfers committed' "$dir/logs/load.log" 2>/dev/null || true; } | tail -n 1 | awk '{print $2+0}'; }
# Waits up to $1 seconds for the command in "${@:2}" to succeed.
within() { local until=$((SECONDS + $1)); shift; until "$@"; do [ "$SECONDS" -lt "$until" ] || return 1; sleep 1; done; }
start_devnet() { "$here/devnet.sh" 4 "$dir" >"$work/devnet-$1.out" 2>&1 & script=$!; }

# 1. Transfers finalize within 60 s.
"$KESTREL" devnet init "$dir" --validators 4
start_devnet 1
within 60 bash -c "[ \$( { grep -o 'load: [0-9]* transfers committed' '$dir/logs/load.log' || true; } | tail -n 1 | awk '{print \$2+0}') -gt 0 ]" \
  || fail "no transfer committed within 60 s"
echo "1. transfers committed: $(committed)"

# 2. kill -9 one node, restart it, and it rejoins.
kill -9 "$(cat "$dir/logs/node-3.pid")"
sleep 5
before=$(highest)
"$KESTREL" node start "$dir" 3 >>"$dir/logs/node-3.log" 2>&1 &
restarted=$!
rejoined() { [ "$(height 3)" -gt "$before" ]; }
within 60 rejoined || fail "node 3 did not commit past height $before within 60 s of its restart"
echo "2. node 3 rejoined at height $(height 3) (others were at $before)"

# 3. Stop everything, start again, and it resumes.
stop_devnet
stopped=$(highest)
start_devnet 2
resumed() { [ "$(highest)" -gt "$stopped" ] && [ "$(committed)" -gt 0 ]; }
sleep 1
: >"$dir/logs/load.log"
within 60 resumed || fail "the devnet did not resume past height $stopped within 60 s"
echo "3. resumed at height $(highest) (stopped at $stopped); transfers committed after the restart: $(committed)"
echo "devnet_smoke passed"
