# M1 finish (PR 10) and M2 core (M2 PR 1): Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** finish M1 (a stable CI, fast verified sends, a one-line install, macOS, a polished CLI), then run validators on the owner's PC and MacBook over the real internet.

**Status:** for the owner (owner direction, 2026-12-16; decision 0054). Built straight through under the standing rule, stacked, stopping only for a decision, a process-rule-3 High or the end.

**Spec:**
- `docs/spec/network.md`: D1 and D4 change; D5 (port mapping), D6 (moving a validator or a wallet) and D7 (faucet) are new. This PR carries the spec text.
- `docs/spec/handshake.md`: B1 (classical key exchange on any devnet address, devnet builds only).
- `crates/cli/README.md`: the output style (marks, home screen, help, tables).

**What exists:** the devnet on loopback (`kestrel devnet init`, `kestrel node start`, `scripts/devnet.sh`), the wallet commands (`wallet create`/`restore`, `receive`, `balance`, `send`, `history`), the 9c-4 look (`crates/cli/src/ui.rs`), CI on Ubuntu and Windows.

## Owner decisions (direction of 2026-12-16)

- **Classical key exchange on any devnet address (Part 2).** Devnet builds (the CLI's `devnet` feature) may use B1's classical X25519 on any address, test keys only, until S3 lands. Authentication stays composite (post-quantum). A release build refuses any non-loopback devnet address. Recorded in decision 0054 and the root `CLAUDE.md` exception.
- **New dependencies approved if small and widely used:** `dialoguer` or `inquire`, `indicatif`, `comfy-table`; `cargo vet` and `cargo deny` checked.

## Proposed rulings (built as written unless the owner says otherwise)

- **P-1: one prompt library, `dialoguer`.** It shares `console` with `indicatif`, so the two add one terminal layer, not two. `inquire` is not added.
- **P-2: `clap_complete` for the completions.** The clap maintainers' own crate; the alternative is hand-written bash and zsh scripts that drift from the commands. Asked here since it is not on the owner's list.
- **P-3: marks.** `◆` title, `?` prompt, `✔` done, `!` warn, `✗` error replace 9c-4's `›` and `✓`. Colours on a terminal only, never with `NO_COLOR`; `--json` unchanged.
- **P-4: `status` and the home screen ask nothing new of the nodes.** Labels and `--json` keep X1e's `DEVNET`. Each node is asked the existing S1 state query for the wallet's account (or the genesis's first account without a wallet). "Nodes" counts the nodes that answered with a verified state; "height" and "last finality" come from the newest verified header (`timestamp_ms`, the proposer's clock, shown as an age). A node's own peer count needs a new query kind, a wire-format change: not in this plan. The home screen waits at most 1.5 s for the nodes, then shows `offline`.
- **P-5: the internet devnet's addresses.** `kestrel devnet init <dir> --validators n --host <host:port>` (n times, in node order; without `--host`, loopback as today). `port` is the node's consensus port and `port + 1` its ingress port. `host` is an IP or a DNS name (CW `Ingress::Dns`). IPv4 only; ports at most 65,534 and no overlapping port pairs on one host. Only a devnet build with a non-loopback host binds `0.0.0.0` and sets `bypass_ip_check` (behind NAT or DNS a peer's source IP is unknown; every connection is still authenticated by its composite key, I1–I3, and the peer set, PS1). Any other build binds `127.0.0.1` and keeps the IP check (Codex plan round 1, High 2). Both keep CW's `local` defaults (private addresses allowed, for a LAN).
- **P-6: port mapping.** `crab_nat` (PCP, then NAT-PMP) and, if neither answers, `igd-next` (UPnP-IGD). Both ports, TCP, a 2-hour lease renewed at half its life, removed on a clean shutdown. One request in flight, each with a timeout, so a router's replies cannot grow anything (Network input rule). A failed mapping never stops the node: it logs once what to do. No third-party echo service.
- **P-7: `kestrel node check <dir> <i>`** maps the ports and reports, on separate lines, the mapping and each peer connection (network D5's budgets):
  - `✔ Reachable from the internet` when the router mapped both ports, to the same external ports, at a public address (not private, not CGNAT `100.64.0.0/10`);
  - otherwise what to do: CGNAT ("your provider shares one address; a relay comes later"), no mapping protocol (turn on UPnP or NAT-PMP; manual forwarding last), double NAT;
  - each other validator's address: `✔ reachable` (a TCP connection that completes) or `✗`.
  It cannot prove reachability from outside without an outside party; the peer lines run from the other machine are that proof.
- **P-8 (owner decision needed; Codex plan round 1, High 1): moving a validator.** Any archive of a bound key is a copy: imported twice it votes twice, and a crash between writing the archive and removing the source leaves two copies. That is the hard rule "a restored or copied consensus key is retired, never reused". Two ways:
  - **(a) A dated devnet exception** (as the transport's): devnet builds only, test keys only, until bind-after-restart lands. `kestrel devnet export <i> <file>` refuses a node that has started (its vote journal partition exists, or BINDING records a vote), first writes a `moved` marker into node i's directory that `node start` refuses, then writes and syncs an owner-only archive (system `tar`, gzip) of node i's data directory with `devnet.json` and the genesis, then removes node i's directory. Open gap: one archive imported twice.
  - **(b) No key moves: provision on the final host.** `kestrel devnet provision` on the MacBook (K7) prints its public key; `devnet init --key <i>=<public key>` on the PC builds the genesis with it; `kestrel devnet join <genesis>` on the MacBook binds (K8 on a reopened record). This is M2's open "bind after restart" (decision 0054), designed with O1: a signer spec change, and slower to build.
  - **Recommended: (a) now, (b) at M2's O1 design.** Until the owner rules, M2-1c builds the wallet's export and import only.
- **P-9: moving a wallet's devnet access.** `kestrel devnet export --wallet <file>` writes `genesis`, `devnet.json` and client key 2 (the PC keeps client 1); the selector records the client, which the wallet locks and authenticates with. `kestrel devnet import <file> <dir>` unpacks it (network D6's limits), checks it, then writes the selector `~/.kestrel/devnet` durably. The wallet's own words are never exported: restore them with `kestrel wallet restore`.
- **P-10: the faucet.** `kestrel faucet <amount>` (devnet builds only) sends `amount` from the test phrase's account 65, funded at genesis for the faucet alone (`ACCOUNTS` becomes 66; new devnets only), to this wallet, through `send`'s verified path. No limit: test funds. A lost nonce race (two machines at once) is retried with the next nonce, at most 3 times.
- **P-12 (owner decision needed; Codex plan round 1): a MacBook validator's durability.** CW syncs with `fsync` on macOS (`sync_all`), which does not force the drive's cache to stable storage (`F_FULLFSYNC`); the signer spec's durability argument covers Linux and WSL2. A process crash or a sleep is safe; a power loss or kernel panic may lose a journaled vote, and a restart could then sign a conflicting one. Recommended: accept for devnet test keys (a laptop rarely loses power), stated in the guide; fix upstream (CW on macOS) before any non-devnet macOS validator.
- **P-11: install.** `scripts/install.sh` builds `kestrel` with `--release --locked --features devnet` (the devnet is what exists until the testnet; `--release-only` builds without it), installs it to `~/.local/bin` (Linux) or `/usr/local/bin` (macOS, `sudo` only if needed), lists every other `kestrel` in `PATH` and offers to remove each (`[y/N]`; with `--yes` it lists them and removes none), and installs bash and zsh completions from `kestrel completions <shell>` (hidden command). One script, `bash` 3.2 compatible (macOS's).

## PR split and order

Each PR is stacked on the one before and builds and passes on its own. Codex budgets: CLI, tooling and tests 1 round; transport configuration and port mapping 2; the validator move 3 (it handles the signer record).

| PR | Branch | Concern | Codex |
| --- | --- | --- | --- |
| 10a | `m1/pr10a-loopback-test` | The flaky loopback test | 1 |
| 10b | `m1/pr10b-send-speed` | Where `send`'s time goes, and its fix | 1 |
| 10c | `m1/pr10c-install` | `scripts/install.sh`, completions | 1 |
| 10d | `m1/pr10d-macos` | macOS CI, portable smoke | 1 |
| 10e | `m1/pr10e-cli-shell` | Help, home screen, marks, `status`, faster start | 1 |
| 10f | `m1/pr10f-guided` | Guided `send`, `wallet create` wizard, `history` table | 1 |
| M2-1a | `m2/pr1a-internet-devnet` | `--host`, `0.0.0.0`, devnet-only classical exchange | 2 |
| M2-1b | `m2/pr1b-port-mapping` | PCP/NAT-PMP/UPnP, `node check` | 2 |
| M2-1c | `m2/pr1c-move` | `devnet export`/`import` (validator and wallet) | 3 |
| M2-1d | `m2/pr1d-faucet-docs` | `kestrel faucet`, "PC + MacBook validators" docs | 1 |

## Task 1 (10a): `net::tests::two_nodes_handshake_over_loopback`

**Root cause (from CI logs, runs 49715420507 and 49695620563, both at `net_tests.rs:127`):** both retry loops are bounded by 100 iterations, meant as 10 s. An iteration lasts 100 ms only when nothing arrives; while one sender's frames arrive at once, iterations take microseconds. In the control, C's frames arrive first, so the 100 iterations end within about a second, before D's dial (CW's dialer, jittered) completes: "a control's frame never arrived" at 3.25 s. Under CPU load the dial is slower still.

- [ ] Test first: run the test 50 times under load (`stress-ng --cpu $(nproc)` or `yes` per core) and record failures.
- [ ] Fix: both loops bounded by a wall-clock deadline (`context.current()`), 10 s for the negative part (the full window always elapses) and 30 s for the control (it ends as soon as both arrive).
- [ ] 50 runs under the same load: 0 failures. Results table in the PR.

## Task 2 (10b): `send`'s time

- [ ] Measure on a release devnet, idle and under load, 10 sends each: time from the signed transfer to (a) first accepted submit, (b) the nonce proven advanced, (c) the receipt found, (d) saved. Log it behind `KESTREL_TRACE_SEND=1` (stderr, not kept).
- [ ] Also a debug build (the owner may have run one) and `--node`.
- [ ] Known suspects: the receipt search walks every height from the last proven without the transfer, one request per height and per receipt index, at the proof channel's 16 a second per node; `pins()` builds a genesis store in a temporary directory on every command.
- [ ] Fix what is ours (smallest change; delete before add), with before and after in the PR. Acceptance: `✔` still means a verified receipt saved first (H2); `devnet_smoke` step 5 still passes.

## Task 3 (10c): install

- [ ] `kestrel completions <bash|zsh>` (hidden), from `clap_complete`.
- [ ] `scripts/install.sh` as P-11; `shellcheck` clean.
- [ ] Run it on this PC (with an old `kestrel` in a temporary `PATH` entry); CI runs it on Ubuntu and macOS with `--yes`.

## Task 4 (10d): macOS

- [ ] `macos-latest` in the `check` matrix (the whole workspace); `devnet_smoke` on macOS too.
- [ ] `devnet-smoke.sh`: no GNU-only `ps`, `sed -i`, `timeout`, `/proc`, `ip netns`; `bash` 3.2.
- [ ] Report every crate that fails on macOS; fix ours, list the rest.

## Task 5 (10e): the shell of the CLI

- [ ] Help: our own, not clap's. A `◆ Kestrel` header, commands grouped (Wallet: `send receive balance history`; Network: `status faucet devnet`; Node: `node start`, `node check`), one short line each, never wrapped mid-word; `kestrel help <cmd>` shows its examples.
- [ ] Bare `kestrel`: the home screen (P-4), as the owner drew it.
- [ ] `kestrel status`: a table (comfy-table), one row per node: node, address, verified height, last finality, state.
- [ ] Marks (P-3), `NO_COLOR`, `--json` unchanged, every argument still accepted.
- [ ] Faster startup: measure `kestrel balance` and the bare `kestrel`; fix what is ours.
- [ ] Snapshot tests for help and the home screen's layout (fixed width, no colour).

## Task 6 (10f): guided flows

- [ ] `kestrel send` with no arguments asks To, then Amount (`?` prompts, `dialoguer`), shows the fee, an arrow-key Yes/No, a spinner while it waits (`indicatif`), then `✔ Finalized in 0.4 s · block N`. Arguments still work, and a script without a terminal is refused a prompt (as today).
- [ ] `wallet create` as a wizard: `✔ 1/3 Words written down`, `✔ 2/3 Checked`, `✔ 3/3 Saved`.
- [ ] `history` as a bordered, aligned table.
- [ ] Before and after, as text, in the PR: `kestrel`, `help`, `send` (guided), `wallet create`, `history`, `status`.

## Task 7 (M2-1a): the internet devnet

- [ ] Spec: D1, D4 and handshake B1 as in this PR.
- [ ] `--host` (P-5); `devnet.json` stores each node's host and port; the loopback-only check becomes "non-loopback only in a devnet build" (`devnet_config_loopback_only` becomes `release_build_refuses_public_address`).
- [ ] Listen on `0.0.0.0`; `bypass_ip_check`; DNS names through CW's `Ingress::Dns`.
- [ ] Test: two nodes on this PC's LAN address (not loopback) handshake.

## Task 8 (M2-1b): port mapping

- [ ] `kestrel-node::portmap` (P-6), spawned through the runtime's `Spawner`; renew; remove on shutdown.
- [ ] `kestrel node check` (P-7).
- [ ] Tests: a fake PCP/NAT-PMP gateway on loopback UDP (success, refusal, silence, an oversized reply); the UPnP fallback against a fake SSDP/IGD on loopback.

## Task 9 (M2-1c): moving a validator and a wallet

- [ ] Spec D6 (P-8, P-9).
- [ ] Tests: `export_refuses_a_started_node`, `export_removes_the_source`, `import_refuses_existing_dir`, `import_refuses_unsafe_members`, `imported_node_starts` (export then import then `node start` votes), `wallet_import_writes_selector`.

## Task 10 (M2-1d): faucet and the guide

- [ ] Spec D7 (P-10); `kestrel faucet <amount>`; test on the devnet smoke.
- [ ] `docs/devnet-internet.md`: "PC + MacBook validators", exact steps (3 validators on the PC and 1 on the MacBook, so the chain keeps finalizing while the MacBook sleeps), port mapping automatic; manual forwarding only as the last resort.

## After this plan (listed in STATUS)

Relay for carrier-grade NAT, token creation, staking.
