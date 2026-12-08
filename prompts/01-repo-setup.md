# Task 1: repository setup (paste into Claude Code in the new, empty repo)

Use the kestrel-dev skill. This task sets up the repository only. Write no protocol code.

**Task:** create the Kestrel 3 workspace skeleton and CI so that every later pull request lands in a clean, checked structure.

**Context:** the kit files are already in the repository. Read `CLAUDE.md`, `docs/STATUS.md` and the Codebase and Development plan sections of `docs/design/kestrel-3-testnet-plan.md` first.

## Build

1. **Workspace.** A Cargo workspace with these crates, each an empty library (or a binary for `cli`):

   | Directory | Package |
   | --- | --- |
   | `crates/crypto` | `kestrel-crypto` |
   | `crates/protocol` | `kestrel-protocol` |
   | `crates/consensus` | `kestrel-consensus` |
   | `crates/execution` | `kestrel-execution` |
   | `crates/signer` | `kestrel-signer` |
   | `crates/node` | `kestrel-node` |
   | `crates/wallet` | `kestrel-wallet` |
   | `crates/cli` | `kestrel-cli` (binary `kestrel`) |
   | `sim/` | `kestrel-sim` |

   Each crate gets a short `README.md` (what it owns, public interface "none yet", invariants from the design). `crates/signer`, `crates/consensus` and `crates/crypto` already have a `CLAUDE.md`; leave those as they are.
2. **Fuzzing.** `fuzz/` set up for cargo-fuzz and excluded from the workspace.
3. **Toolchain.** A `rust-toolchain.toml` pinning a current stable Rust version, Rust edition 2024, and a committed `Cargo.lock`.
4. **Commonware.** Pin it at release v2026.11.0, commit `2a4fd93`. Use the published crates of that release if they exist; otherwise use a git dependency at that exact revision. Add it only to crates that will use it, and only once they do. For now, record the pin in `docs/spec/consensus.md` as a one-line placeholder.
5. **Supply chain.**
   - `deny.toml` for cargo-deny: licenses, bans and advisories.
   - `cargo vet init`.
   - `.gitignore` covering `target/`, `*-data/`, `.env*`, `*.key` and `*.journal`.
6. **CI** (`.github/workflows/ci.yml`), on every pull request, on both `ubuntu-latest` and `windows-latest`:
   - `cargo fmt --all -- --check`
   - `cargo clippy --workspace --all-targets --locked -- -D warnings`
   - `cargo nextest run --workspace --locked`
   - `cargo deny check`, `cargo audit` and `cargo vet` (Linux only is fine)
7. **Nightly workflow** (`.github/workflows/nightly.yml`): placeholder jobs for fuzzing and long simulations that do nothing yet, with a one-line comment each.
8. **License.** MIT OR Apache-2.0: both license files, plus the field in every `Cargo.toml`.
9. **Decision record.** `docs/decisions/0001-adopt-testnet-plan.md` already exists; don't change it.

## Done when

- CI passes on Linux and Windows for this pull request.
- `docs/STATUS.md` marks repository setup done, with "Spec: signer" as the next step.
- The pull request template is filled.

## Constraints

- No protocol logic, no placeholder modules with fake behaviour, and no extra dependencies beyond what this task needs.
- Commit on a branch named `setup/workspace`. Never push to `main`.
