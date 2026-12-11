#!/usr/bin/env bash
# Downloads the Quint Rust evaluator once per nightly run, through Quint's own download code, so
# the model jobs never fetch it themselves. Quint 0.35.0 sends no token (its GitHubClient sets
# only User-Agent and Accept), so GitHub's unauthenticated rate limit applies: retry with a
# pause. A failure here is infrastructure, never a model result, and says so.
# Needs QUINT_VERSION and QUINT_EVALUATOR; runs in a scratch directory.
set -euo pipefail

infra() {
  echo "::error title=Infrastructure failure (not a model result)::$1"
  exit 1
}

npm install --no-save "@informalsystems/quint@${QUINT_VERSION}" ||
  infra "npm could not install @informalsystems/quint@${QUINT_VERSION}"
manager="$PWD/node_modules/@informalsystems/quint/dist/src/rust/binaryManager.js"
pinned=$(node -p "require('$manager').QUINT_EVALUATOR_VERSION")
if [ "$pinned" != "$QUINT_EVALUATOR" ]; then
  echo "::error title=Workflow pin mismatch::quint ${QUINT_VERSION} pins evaluator ${pinned}, the workflow says ${QUINT_EVALUATOR}"
  exit 1
fi

dir="${QUINT_HOME:-$HOME/.quint}/rust-evaluator-${QUINT_EVALUATOR}"
attempts=4
for attempt in $(seq 1 "$attempts"); do
  # A failed attempt may leave a partial archive, which Quint would otherwise reuse.
  rm -rf "$dir"
  if node -e "require('$manager').getRustEvaluatorPath().then(p => console.log(p), e => { console.error(e.message); process.exit(1); })" &&
    [ -x "$dir/quint_evaluator" ]; then
    echo "Quint evaluator ${QUINT_EVALUATOR} fetched on attempt ${attempt}"
    exit 0
  fi
  if [ "$attempt" -lt "$attempts" ]; then
    pause=$((60 * attempt))
    echo "Attempt ${attempt} of ${attempts} failed; retrying in ${pause} s"
    sleep "$pause"
  fi
done
rm -rf "$dir"
infra "could not download the Quint Rust evaluator ${QUINT_EVALUATOR} from GitHub after ${attempts} attempts (rate limit or network). No model was run."
