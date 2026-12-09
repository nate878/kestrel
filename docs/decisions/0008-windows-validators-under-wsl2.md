# 0008: Windows validators run under WSL2 on the testnet

Date: 2026-12-08
Status: accepted

## Context

The design promised native Windows validators. Commonware's tokio storage backend does not build on Windows at `2a4fd93`. The module is gated only on `not(wasm32)` (`runtime/src/storage/mod.rs:161-163`), but `runtime/src/storage/tokio/blob.rs:23` imports `std::os::unix::fs::FileExt` unconditionally. Even the non-Linux paths use its Unix positional I/O (`read_exact_at`, `write_all_at`; `blob.rs:354-362`).

## Decision

- **Validators:** for the testnet, Windows validators run under WSL2 (Ubuntu 24.04), with the data directory inside the WSL2 Linux filesystem, not under `/mnt/c`. The signer spec's Linux flush test applies inside WSL2. The Windows write-cache property check is dropped. S5 runs its Windows tests under WSL2, including host sleep and wake, `wsl --shutdown` and a host power cut.
- **Native Windows:** native Windows validators wait for upstream Commonware support (issue drafted in `docs/spec/consensus.md`).
- **Wallet:** the CLI wallet may stay native on Windows if it does not need Commonware's storage backend.

## Alternatives considered

- **Patch Commonware's storage for Windows ourselves:** rejected; it is a new storage port under the signer, and that safety surface belongs upstream.
- **Drop Windows validators:** rejected; friends run Windows.

## Consequences

One storage code path (Linux `fdatasync`) for every validator. Flush durability on Windows now also depends on WSL2's virtual disk passing flushes to the drive, which software cannot verify (accepted gap AR1); S5 measures it. Windows operators install WSL2. CI's Windows job must cover only crates that build there once validator crates use Commonware storage. Revisit when Commonware supports Windows storage.
