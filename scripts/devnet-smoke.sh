#!/usr/bin/env bash
# CI job `devnet_smoke` (network D3), n = 4, on real processes over loopback:
# 1. transfers finalize within 60 s of the start;
# 2. one node killed with kill -9 and restarted rejoins: within 60 s it commits past the
#    height the others had reached when it restarted;
# 3. the whole devnet stopped and started again resumes: within 60 s it commits past the
#    height it had stopped at;
# 1b. the wallet, end to end (a `devnet` build): wallet A restores the funded test phrase,
#    sends 5 KSTL to wallet B (a second HOME, BIP-39's "legal winner" phrase), and both see it
#    verified; a `devnet.json` naming another devnet's nodes verifies nothing (wallet-trust
#    X1b, `devnet_node_list_untrusted`);
# 5. on an idle devnet (nodes only, no load: empty blocks), five sends each finalize: an empty
#    block before the payment's is skipped, not taken for a bad node (Codex 9c-3 round 1);
# 4. a client flooding every node's ingress channels with frames of the network's
#    `MAX_MESSAGE` for 30 s (network C2) leaves the devnet committing, and no node's resident
#    memory above `RSS_MAX_KB` (C2's queues are at most 212,604,928 bytes; the rest is margin).
# `KESTREL` names the binary (default target/release/kestrel). Exits non-zero on failure,
# after printing the logs' tails.
set -euo pipefail
export KESTREL=${KESTREL:-target/release/kestrel}
here=$(cd "$(dirname "$0")" && pwd)
work=$(mktemp -d)
dir=$work/devnet
# Wallet A's HOME; `devnet init` records the devnet there (X1a).
export HOME=$work/a
mkdir -p "$HOME"
script=""
restarted=""
flooder=""
RSS_MAX_KB=$((1024 * 1024))

fail() {
  echo "::error::devnet_smoke: $*"
  for f in "$dir"/logs/*.log; do echo "== $f"; tail -n 20 "$f"; done
  exit 1
}
stop_devnet() {
  [ -z "$script" ] || { kill "$script" 2>/dev/null || true; wait "$script" 2>/dev/null || true; }
  [ -z "$restarted" ] || { kill "$restarted" 2>/dev/null || true; wait "$restarted" 2>/dev/null || true; }
  [ -z "$flooder" ] || { kill "$flooder" 2>/dev/null || true; wait "$flooder" 2>/dev/null || true; }
  script="" restarted="" flooder=""
}
trap 'stop_devnet; rm -rf "$work"' EXIT

# The last committed height node $1 reported (0 if none yet).
height() { { grep -o 'committed height [0-9]*' "$dir/logs/node-$1.log" 2>/dev/null || true; } | awk '{v = $3} END {print v + 0}'; }
# The highest height any node reported.
highest() { local h=0 i; for i in 0 1 2 3; do h=$(( $(height "$i") > h ? $(height "$i") : h )); done; echo "$h"; }
# The load's last committed-transfer count (0 if none yet).
committed() { { grep -o 'load: [0-9]* transfers committed' "$dir/logs/load.log" 2>/dev/null || true; } | awk '{v = $2} END {print v + 0}'; }
# Waits up to $1 seconds for the command in "${@:2}" to succeed.
within() { local until=$((SECONDS + $1)); shift; until "$@"; do [ "$SECONDS" -lt "$until" ] || return 1; sleep 1; done; }
start_devnet() { "$here/devnet.sh" 4 "$dir" >"$work/devnet-$1.out" 2>&1 & script=$!; }

# 1. Transfers finalize within 60 s.
"$KESTREL" devnet init "$dir" --validators 4
start_devnet 1
some_committed() { [ "$(committed)" -gt 0 ]; }
within 60 some_committed || fail "no transfer committed within 60 s"
echo "1. transfers committed: $(committed)"

# 1b. The wallet, end to end.
TEST_WORDS="abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art"
LEGAL_WINNER="legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth useful legal winner thank year wave sausage worth title"
b=$work/b
mkdir -p "$b/.kestrel" && cp "$HOME/.kestrel/devnet" "$b/.kestrel/"
printf '%s\n' "$TEST_WORDS" n | "$KESTREL" wallet restore >/dev/null 2>&1 || fail "wallet A's restore failed"
printf '%s\n' "$LEGAL_WINNER" n | HOME=$b "$KESTREL" wallet restore >/dev/null 2>&1 || fail "wallet B's restore failed"
to=$(HOME=$b "$KESTREL" receive --json | grep -o '"address":"[^"]*"' | cut -d'"' -f4)
[ -n "$to" ] || fail "kestrel receive --json gave no address"
sent=$(printf '%s\n' y | "$KESTREL" send 5 "$to" --json 2>&1) || fail "kestrel send failed: $sent"
grep -q '"finalized":true' <<<"$sent" || fail "the payment was not finalized: $sent"
grep -q '"balance":5000000000' <(HOME=$b "$KESTREL" balance --json) || fail "wallet B's balance is not 5 KSTL"
tx=$(grep -o '"tx":"[0-9a-f]*"' <<<"$sent")
grep -q "$tx" <("$KESTREL" history --json) || fail "wallet A's history does not list the payment $tx"
# Network D6 and D7: an empty wallet in a home that imported this devnet's access (client 2)
# takes 7 KSTL from the faucet (its account created by the payment), verifies exactly 7, and
# lists the faucet's verified receipt.
LETTER_ADVICE="letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic avoid letter advice cage absurd amount doctor acoustic bless"
d=$work/d
mkdir -p "$d"
"$KESTREL" devnet export --wallet "$work/access" >/dev/null || fail "kestrel devnet export failed"
HOME=$d "$KESTREL" devnet import "$work/access" "$work/imported" >/dev/null || fail "kestrel devnet import failed"
printf '%s\n' "$LETTER_ADVICE" n | HOME=$d "$KESTREL" wallet restore >/dev/null 2>&1 || fail "wallet D's restore failed"
faucet=$(HOME=$d "$KESTREL" faucet 7 --json 2>&1) || fail "kestrel faucet failed: $faucet"
grep -q '"finalized":true' <<<"$faucet" && grep -q '"amount":7000000000' <<<"$faucet" \
  || fail "the faucet payment was not finalized: $faucet"
grep -q '"balance":7000000000[,}]' <(HOME=$d "$KESTREL" balance --json) || fail "the imported wallet's balance is not exactly 7 KSTL"
ftx=$(grep -o '"tx":"[0-9a-f]*"' <<<"$faucet")
grep -q "$ftx" <(HOME=$d "$KESTREL" history --json) || fail "the imported wallet's history does not list the faucet's receipt $ftx"
other=$work/other mixed=$work/mixed
mkdir -p "$work/c/.kestrel"
HOME=$work/c "$KESTREL" devnet init "$other" --validators 4 >/dev/null
cp -r "$other" "$mixed" && rm -r "$mixed/clients" && cp -r "$dir/clients" "$dir/devnet.json" "$mixed/"
echo "$mixed" >"$work/c/.kestrel/devnet"
printf '%s\n' "$TEST_WORDS" n | HOME=$work/c "$KESTREL" wallet restore >/dev/null 2>&1 || fail "wallet C's restore failed"
rc=0; untrusted=$(HOME=$work/c "$KESTREL" balance --node 0 2>&1) || rc=$?
[ "$rc" -eq 2 ] && ! grep -q Balance <<<"$untrusted" || fail "another devnet's node list was trusted (exit $rc): $untrusted"
echo "1b. wallet: sent 5 KSTL, verified ($(grep -o '"seconds":[0-9.]*' <<<"$sent")); B's balance 5 KSTL; an empty imported wallet (client 2) took 7 from the faucet, verified 7 and listed its receipt; another devnet's node list verified nothing"

# 2. kill -9 one node, restart it, and it rejoins.
kill -9 "$(cat "$dir/logs/node-3.pid")"
sleep 5
"$KESTREL" node start "$dir" 3 >>"$dir/logs/node-3.log" 2>&1 &
restarted=$!
# The others' reports from after the restart: above anything node 3 had stored when killed,
# so passing them takes commits made since (heights are reported every 10 s).
sleep 12
before=$(highest)
rejoined() { [ "$(height 3)" -gt "$before" ]; }
within 60 rejoined || fail "node 3 did not commit past height $before within 60 s of its restart"
echo "2. node 3 rejoined at height $(height 3) (others were at $before)"

# 3. Stop everything, start again, and it resumes.
stop_devnet
stopped=$(highest)
: >"$dir/logs/load.log"
start_devnet 2
# (The load's log was emptied before the restart: its count restarts with it.)
resumed() { [ "$(highest)" -gt "$stopped" ] && [ "$(committed)" -gt 0 ]; }
within 60 resumed || fail "the devnet did not resume past height $stopped within 60 s"
echo "3. resumed at height $(highest) (stopped at $stopped); transfers committed after the restart: $(committed)"

# 4. A flooding client: the devnet keeps committing, and memory stays bounded.
"$KESTREL" devnet flood "$dir" 2 >"$dir/logs/flood.log" 2>&1 &
flooder=$!
flooding=$(highest)
peak=0
for _ in $(seq 30); do
  sleep 1
  kill -0 "$flooder" 2>/dev/null || fail "the flooding client stopped: $(cat "$dir/logs/flood.log")"
  for i in 0 1 2 3; do
    pid=$(cat "$dir/logs/node-$i.pid")
    # Resident memory in kB, from `ps` (Linux and macOS alike).
    rss=$(ps -o rss= -p "$pid" 2>/dev/null | tr -d ' ') || fail "node $i is not running"
    [ -n "$rss" ] || fail "node $i is not running"
    peak=$(( rss > peak ? rss : peak ))
  done
done
[ "$peak" -le "$RSS_MAX_KB" ] || fail "a node's resident memory reached $peak kB under the flood (bound $RSS_MAX_KB kB)"
flooded() { [ "$(highest)" -gt "$flooding" ]; }
within 30 flooded || fail "the devnet stopped committing under the flood (height $flooding)"
grep -q 'flood: [1-9][0-9]* frames sent' "$dir/logs/flood.log" || fail "the flooding client sent nothing"
echo "4. under the flood ($(grep -o 'flood: [0-9]* frames sent' "$dir/logs/flood.log" | tail -n 1) in its last 10 s): height $flooding -> $(highest), peak node RSS $peak kB"

# 5. An idle devnet: nodes only, so most blocks are empty.
stop_devnet
pids=()
for i in 0 1 2 3; do "$KESTREL" node start "$dir" "$i" >>"$dir/logs/node-$i.log" 2>&1 & pids+=("$!"); done
idle_from=$(highest)
idle() { [ "$(highest)" -gt "$idle_from" ]; }
within 60 idle || { kill "${pids[@]}"; fail "the idle devnet did not commit past height $idle_from"; }
for n in 1 2 3 4 5; do
  out=$(printf '%s\n' y | "$KESTREL" send 0.1 "$to" --json 2>&1) && grep -q '"finalized":true' <<<"$out" \
    || { kill "${pids[@]}"; fail "send $n on the idle devnet: $out"; }
done
kill "${pids[@]}"; wait "${pids[@]}" 2>/dev/null || true
echo "5. idle devnet: five sends finalized"
echo "devnet_smoke passed"
