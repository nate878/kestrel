# kestrel-cli

Owns the `kestrel` binary and its output style.

**Spec:** None; it presents the other crates.

## Public interface

- `kestrel devnet init <DIR> --validators <N>` (network D1, D2): a new devnet of N validators (4, 7, 10, 13, 16 or 19) in DIR, which must not exist. Init creates DIR itself with one exclusive, owner-only `mkdir`, writes `init-unfinished` in it first and removes it last; nothing loads a directory holding that marker, and an interrupted init is removed by hand. Each node's signer record is provisioned in its own runtime (signer K7), the genesis is built from the exported public keys, each record is bound to the genesis's chain (K8), and each node's stores are created. It writes `devnet.json`, `genesis`, `node-<i>/` and `clients/client-<k>.key` (4 fresh client keys, owner-only files). The genesis funds the published test phrase's accounts 0–64 (crypto `kdf.json`): account 0 is the wallets', 1–64 the load's. Node i listens on 127.0.0.1 ports 30000 + i (consensus) and 31000 + i (ingress).
- `kestrel devnet load <DIR>` (hidden; plan Task 8): the load client. Over client 0's ingress link it sends 300 transfers a second from accounts 1–64 to every node (network T1), learning each account's committed nonce and `recent` (the lowest live node's tip) from state proofs, and prints the transfers committed every 10 s. It checks each proof only against the replying node's header: it is a load generator, not a wallet.
- `scripts/devnet.sh n dir` (network D3) runs `init` if `dir` is missing, then n nodes and the load client, logging to `dir/logs/`; it stops them all on exit. `scripts/devnet-smoke.sh` is CI's `devnet_smoke`.
- `kestrel receive`, `kestrel balance`, `kestrel history` (wallet-trust S1, E4, H1–H4): need no passphrase; the address is kept in clear beside the sealed seeds (W4). `receive` shows the address, a QR code and an OSC 52 copy on a terminal. `balance` shows the balance proven at the newest header a node proves, saved before it is shown (W2), with P2's mark when stale. `history` lists this wallet's sent payments, each saved proof re-verified offline; incoming payments come in M2 (they need a node's account index).
- `kestrel send <AMOUNT> <ADDRESS>`: checks the address offline (spaces allowed), asks the passphrase if one was set, proves the account's state, shows the address, amount and fee, asks `Send? [y/n]`, then sends to every node until the receipt is found, verified on a finalized block and saved: `✔ Finalized in N s`. After 30 s without one: H3's or P3's line.
- Global: `--json` (one object on stdout), `--node <i>` (ask only node i); `kestrel help <command>` shows examples. Exit status 0 on success, 1 on a refusal or error, 2 when nothing could be verified (P1, B2, C5).
- **`devnet` feature** (wallet-trust X1a–X1e; never in a release build, CI `release_has_no_devnet`): `devnet init` also records the devnet in `~/.kestrel/devnet` and prints the command that copies it to a second `HOME`; each wallet command reads that line once, trusts only that devnet's genesis, locks its `clients/client-1.key` for its run, and labels every output `DEVNET`.
- `kestrel wallet create` (plan Task 11; wallet-trust W4): shows 24 fresh words once on the terminal in a numbered four-column grid, then clears the screen. A release build then asks for three of them back (one from each third), unless the person answers y to `Skip check? Only if you've stored the words safely [y/n]`; a devnet build skips the check. It offers a separate recovery phrase the same way, then the passphrase (below), and saves the wallet in `~/.kestrel/wallet` (owner-only). It needs a terminal on standard input: the words go to `/dev/tty` only, written straight to it, never to the output, `--json` or an error; the words asked back are typed without echo.
- `kestrel wallet restore`: the 24 words, then the separate recovery phrase if the wallet has one, then the passphrase. Read without echo from the terminal or, when standard input is not a terminal (a script), one line each from it, unbuffered into zeroizing buffers. `~/.kestrel/wallet` must be a directory (not a link) only its owner can open, in a `~/.kestrel` only its owner can change. Both commands refuse an existing wallet and print `✔ Wallet created` or `✔ Wallet restored` and the address, or `{"address": ...}` with `--json`.
- **The passphrase** (owner, decision 0054) is optional. A devnet build never asks: the seeds are stored unsealed in the owner-only directory. A release build asks twice; a mismatch asks again; Enter on an empty one warns that anyone with access to the computer can spend, and asks `Continue? [y/n]` (n asks again). `send` asks for it only when one was set. Any answer but y or n asks again; the end of a script's answers stops with nothing saved.
- **Install:** `scripts/install.sh` builds the release binary (with the `devnet` feature; `--release-only` without), installs it to `~/.local/bin` (Linux) or `/usr/local/bin` (macOS, `sudo` only if needed), lists every other `kestrel` in `PATH` and asks `[y/N]` before removing each (`--yes`: asks nothing, removes nothing), and installs bash and zsh completions from `kestrel completions <bash|zsh>` (hidden; X1e's label is a shell comment, after zsh's `#compdef` line). It replaces files by a rename beside them, never by writing through a link, and checks an entry again after the person answers before removing it. One script for both systems, `bash` 3.2 compatible.
- **Bare `kestrel`: the home screen** (plan P-4): the title line with the newest verified block and how many nodes verified (`◆ Kestrel · DEVNET · block 131,825 · 4/4 nodes`), the balance and the address, then the commands by group. It asks each node the state query within 1.5 s in all, saves what it shows first (W2), and without a chain or a wallet says what to do.
- `kestrel status`: one table row per node (address, verified height, the block's age, `✔ verified` or `✗` and why), then `n/m nodes verified · block N`. Exit status 2 when no node verified.
- `kestrel help` (and `-h`, `--help`): our own screen, the commands grouped (Wallet, Network, Node), one line each, at most 60 columns (`help_lists_every_command`); `kestrel help <command>` is clap's, with its examples.
- `kestrel node start <DIR> <INDEX>` (network D2): runs node INDEX of the devnet in DIR until it must stop; prints its committed height every 10 s and, on stopping, why. It exits non-zero.

## Output style

The look is `src/ui.rs`'s (owner, decision 0054), for every command:
- **Layout:** a header `◆ Kestrel · DEVNET` (`◆ Kestrel` in a release build; `◆` cyan, `Kestrel` bold, the rest dim), then a blank line; dim section rules `── Title ───`; a two-space margin; one blank line between blocks; prose wrapped at the terminal's width, at most 60 columns.
- **Marks:** `◆` the title; prompts `?`; `✔` green for done or verified; `!` yellow for warnings; `✗` red for errors, then one dim line of what to do. Secondary text is dim.
- **The 24 words** in a numbered four-column grid.
- **Addresses** are shown in full, in groups of four characters, on two aligned lines (four on a narrow terminal); never shortened.
- **Label columns** are aligned.
- **Amounts** are in KSTL, each with the fewest decimals it needs and at least two, the integer parts right-aligned so the decimal points line up: `Amount  5.00 KSTL` over `Fee     0.002762 KSTL` (owner, decision 0054). Thousands take commas. Typed amounts allow at most 9 decimals.
- **Results** go to stdout, and `send`'s one progress line on a terminal; errors to stderr; prompts to the terminal (stderr in a script).
- **Colour** only on a terminal, and never with `NO_COLOR` or into a pipe.
- **`--json`**: one object per command on stdout, amounts in base units (10⁹ per KSTL); a failure is `{"error": ...}` on stderr with the same exit status.
- `--json` is unchanged by the look. A devnet build starts every text stream with the header, and with `--json` with the line `DEVNET`; every `--json` object has `"network": "DEVNET"` (X1e).

## Invariants

- The binary holds no protocol logic of its own.
- No command takes or prints a secret key: consensus keys are drawn inside signer records, and client keys are written only to their owner-only files. A wallet's words are shown on the terminal only, once.
- The devnet's account keys come from a published phrase: test balances only.
