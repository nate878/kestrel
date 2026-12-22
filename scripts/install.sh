#!/usr/bin/env bash
# scripts/install.sh: build `kestrel` and install it, with bash and zsh completions.
# Linux installs to ~/.local/bin, macOS to /usr/local/bin (sudo only if that needs it).
# Any other `kestrel` in PATH is listed, and each is offered for removal.
#
#   scripts/install.sh              the devnet build (the devnet is what exists until the testnet)
#   scripts/install.sh --release-only   a build without the devnet
#   scripts/install.sh --yes        no questions: lists other copies and removes none
#
# Runs under macOS's bash 3.2: no associative arrays, mapfile or ${x,,}.
set -euo pipefail

features="--features devnet"
assume_yes=0
for arg in "$@"; do
  case "$arg" in
    --release-only) features="" ;;
    --yes) assume_yes=1 ;;
    -h | --help)
      sed -n '2,9p' "$0" | sed 's/^# \{0,1\}//'
      exit 0
      ;;
    *)
      echo "install.sh: unknown option $arg (try --help)" >&2
      exit 2
      ;;
  esac
done

say() { printf '  %s\n' "$*"; }
ok() { printf '  \342\234\224 %s\n' "$*"; }
warn() { printf '  ! %s\n' "$*" >&2; }
die() {
  printf '  \342\234\227 %s\n' "$*" >&2
  exit 1
}

# yes_no QUESTION: true on y. With --yes, or without a terminal, always no.
yes_no() {
  [ "$assume_yes" -eq 0 ] && [ -r /dev/tty ] || return 1
  local answer
  printf '  ? %s [y/N] ' "$1" >/dev/tty
  read -r answer </dev/tty || return 1
  case "$answer" in y | Y | yes) return 0 ;; *) return 1 ;; esac
}

# A directory entry with its directory resolved (no `realpath` on older macOS): the entry
# itself, not what a link at it points to.
entry() {
  local dir
  dir=$(cd -P "$(dirname "$1")" 2>/dev/null && pwd) || return 1
  printf '%s/%s\n' "$dir" "$(basename "$1")"
}

# The file a path finally names, links followed.
physical() {
  local path=$1 n=0 target
  path=$(entry "$path") || return 1
  while [ -L "$path" ] && [ "$n" -lt 40 ]; do
    target=$(readlink "$path")
    case "$target" in /*) ;; *) target="$(dirname "$path")/$target" ;; esac
    path=$(entry "$target") || return 1
    n=$((n + 1))
  done
  printf '%s\n' "$path"
}

# Writes the output of "${@:2}" to $1 through a temporary file beside it, renamed last, so a
# failure leaves the old file and a link at $1 is replaced, never followed.
write_atomic() {
  local dest=$1 tmp
  shift
  [ ! -d "$dest" ] || die "$dest is a directory; move it away and run this again."
  tmp=$(mktemp "$(dirname "$dest")/.kestrel.XXXXXX") || die "Cannot write beside $dest."
  if "$@" >"$tmp"; then
    mv -f "$tmp" "$dest"
  else
    rm -f "$tmp"
    die "Could not write $dest."
  fi
}

# Runs "$@", with sudo only if the directory of the last argument is not writable.
maybe_sudo() {
  local last
  for last in "$@"; do :; done
  if [ -w "$(dirname "$last")" ]; then "$@"; else sudo "$@"; fi
}

root=$(cd "$(dirname "$0")/.." && pwd)
case "$(uname -s)" in
  Linux) bin_dir="$HOME/.local/bin" ;;
  Darwin) bin_dir="/usr/local/bin" ;;
  *) die "Unsupported system $(uname -s): Kestrel runs on Linux and macOS (Windows under WSL2)." ;;
esac
command -v cargo >/dev/null || die "cargo not found. Install Rust from https://rustup.rs, then run this again."

printf '\n  \342\227\206 Kestrel install\n\n'
say "Building (release$([ -n "$features" ] && echo ', devnet')): this takes a few minutes the first time."
# shellcheck disable=SC2086 # $features is empty or one flag and its value.
built=$(cd "$root" && cargo build -p kestrel-cli --release --locked $features \
  --message-format=json-render-diagnostics |
  grep -o '"executable":"[^"]*/kestrel"' | tail -n 1 | cut -d'"' -f4) ||
  die "The build failed; see the errors above."
# The binary this build produced, as Cargo reports it (whatever the target directory).
[ -n "$built" ] && [ -x "$built" ] || die "The build did not report its kestrel binary."
ok "Built $("$built" --version 2>/dev/null | tail -n 1)"

mkdir -p "$bin_dir" 2>/dev/null || maybe_sudo mkdir -p "$bin_dir"
target="$bin_dir/kestrel"
[ ! -d "$target" ] || die "$target is a directory; move it away and run this again."
# Copied beside the target, then renamed: an interrupted install leaves the old one working.
maybe_sudo install -m 0755 "$built" "$bin_dir/.kestrel.new"
maybe_sudo mv -f "$bin_dir/.kestrel.new" "$target"
ok "Installed $target"

# Other copies in PATH: each directory entry is offered for removal, by its resolved name.
mine=$(physical "$target")
seen="
"
rest="$PATH:"
while [ -n "$rest" ]; do
  dir=${rest%%:*}
  rest=${rest#*:}
  [ -n "$dir" ] || dir=.
  [ -f "$dir/kestrel" ] && [ -x "$dir/kestrel" ] || continue
  candidate=$(entry "$dir/kestrel") || continue
  case "$seen" in *"
$candidate
"*) continue ;; esac
  seen="$seen$candidate
"
  # The one just installed, or a link to it.
  [ "$(physical "$candidate")" = "$mine" ] && continue
  warn "Another kestrel is in your PATH: $candidate"
  if yes_no "Remove $candidate?"; then
    # Checked again after the answer: still a file or link, at the same resolved name.
    if [ "$(entry "$dir/kestrel")" = "$candidate" ] && [ ! -d "$candidate" ] &&
      { [ -f "$candidate" ] || [ -L "$candidate" ]; }; then
      maybe_sudo rm -f -- "$candidate" && ok "Removed $candidate"
    else
      warn "$candidate changed while you answered; kept it."
    fi
  else
    say "Kept $candidate."
  fi
done

# Completions: generated by the binary itself, so they always match its commands.
data="${XDG_DATA_HOME:-$HOME/.local/share}"
bash_file="$data/bash-completion/completions/kestrel"
zsh_dir="$data/zsh/site-functions"
mkdir -p "$(dirname "$bash_file")" "$zsh_dir"
write_atomic "$bash_file" "$target" completions bash
write_atomic "$zsh_dir/_kestrel" "$target" completions zsh
ok "Completions for bash and zsh"
zshrc="${ZDOTDIR:-$HOME}/.zshrc"
if [ -f "$zshrc" ] || [ "$(basename "${SHELL:-}")" = zsh ]; then
  if ! grep -q 'kestrel completions' "$zshrc" 2>/dev/null; then
    {
      echo ''
      echo '# kestrel completions (scripts/install.sh)'
      # %q: the path as one shell word, whatever characters it holds.
      printf 'fpath=(%q $fpath)\n' "$zsh_dir"
      echo 'autoload -Uz compinit && compinit'
    } >>"$zshrc"
    say "Added the completions to $zshrc."
  fi
fi
if [ "$(basename "${SHELL:-}")" = bash ]; then
  # Linux's bash-completion loads the file by itself; otherwise source it.
  say "bash: if completion does not work in a new terminal, add this line to ~/.bash_profile:"
  printf '    . %q\n' "$bash_file"
fi

# Is the new one what `kestrel` runs?
case ":$PATH:" in
  *":$bin_dir:"*)
    found=$(command -v kestrel || true)
    if [ -n "$found" ] && [ "$(physical "$found")" != "$mine" ]; then
      warn "kestrel still runs $found, earlier in your PATH than $bin_dir."
    fi
    ;;
  *) warn "$bin_dir is not in your PATH. Add it: echo 'export PATH=\"$bin_dir:\$PATH\"' >> ~/.profile" ;;
esac
printf '\n  Open a new terminal, then run: kestrel\n\n'
