#!/usr/bin/env bash
# Network D3: `scripts/devnet.sh n dir` runs a local devnet of n validators from `dir`.
# It creates the devnet only if `dir` does not exist; run again with the same `dir`, it
# restarts the same devnet. It starts n `kestrel node start` processes and the load client,
# logs each to `dir/logs/`, and stops every one of them when it exits (Ctrl-C included).
# Test keys only: never put a real key in `dir`. `KESTREL` names the binary (default `kestrel`).
set -euo pipefail
n=${1:?usage: scripts/devnet.sh n dir}
dir=${2:?usage: scripts/devnet.sh n dir}
kestrel=${KESTREL:-kestrel}

[ -e "$dir" ] || "$kestrel" devnet init "$dir" --validators "$n"
mkdir -p "$dir/logs"

pids=()
stop() {
  trap - EXIT INT TERM
  [ "${#pids[@]}" -eq 0 ] || kill "${pids[@]}" 2>/dev/null || true
  wait 2>/dev/null || true
}
trap stop EXIT
trap 'exit 130' INT TERM

for ((i = 0; i < n; i++)); do
  "$kestrel" node start "$dir" "$i" >>"$dir/logs/node-$i.log" 2>&1 &
  pids+=("$!")
  echo "$!" >"$dir/logs/node-$i.pid"
done
"$kestrel" devnet load "$dir" >>"$dir/logs/load.log" 2>&1 &
pids+=("$!")
echo "$!" >"$dir/logs/load.pid"
echo "devnet: $n nodes and the load client running from $dir (logs in $dir/logs); Ctrl-C stops them."
wait
