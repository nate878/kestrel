# Devnet demo: the wallet on a local devnet

The exact commands, from a clean checkout, for a four-validator devnet on this PC and the wallet against it. Test keys only: the devnet's accounts come from a published phrase.

The sample output is from runs on 2026-12-16 (branch `m1/pr9c4-wallet-ux`, release build, n = 4, the load client running), shown without colour. Heights, times, fees and transaction IDs will differ; addresses made by `wallet create` are new each time.

## 1. Build (once)

```bash
scripts/install.sh
```

It builds the devnet build, installs `kestrel` to `~/.local/bin` (Linux) or `/usr/local/bin` (macOS), offers to remove any older `kestrel` in your `PATH`, and installs bash and zsh completions. Open a new terminal afterwards. (To run from the checkout instead: `cargo build -p kestrel-cli --release --locked --features devnet` and `export PATH=$PWD/target/release:$PATH`.)

The `devnet` feature makes this a devnet build: every output starts with the header `Kestrel · DEVNET`, and the wallet asks no passphrase. A release build has no chain yet and refuses the wallet's chain commands.

## 2. Terminal 1: start the devnet

```bash
scripts/devnet.sh 4 ~/kestrel-devnet
```

```text
  Kestrel · DEVNET

  ── Devnet ────────────────────────────────────────────────

  ✓ Created 4 validators
    in /home/you/kestrel-devnet

  ✓ Now this machine's current devnet

  For a wallet in a second HOME ($B), copy it:
    mkdir -p "$B/.kestrel" && cp /home/you/.kestrel/devnet "$B/.kestrel/"

  Start node i with:
    kestrel node start /home/you/kestrel-devnet <i>
devnet: 4 nodes and the load client running from /home/you/kestrel-devnet (logs in /home/you/kestrel-devnet/logs); Ctrl-C stops them.
```

Leave it running. Ctrl-C stops every node; running the same line again restarts the same devnet.

## 3. Terminal 2: your wallet

```bash
kestrel wallet create
```

It shows 24 words once, on the terminal only, then clears the screen and offers a separate recovery phrase. A devnet build asks no passphrase and skips the three-word check:

```text
  Kestrel · DEVNET

  ── New wallet ────────────────────────────────────────────

  Write down the 24 words of your wallet, in order.
  They are shown only now. Anyone who has them can spend
  from this wallet.

   1 ••••••      2 ••••••      3 •••         4 ••••
   …
  21 •••••••    22 •••••      23 •••••••    24 •••••••

  › Press Enter when you have written them down

  [the screen clears]
  Kestrel · DEVNET

  ── New wallet ────────────────────────────────────────────

  › Add a separate recovery phrase? It takes the account
    back if your words are lost or stolen. [y/n] n

  ✓ Wallet created

  Address  k1q8 64fx ff0n veyk n5pw ym5x gxxq lmr8
           vlg4 c0ka wk65 xl36 yvlq 00sq zat2 a
```

(The sample run's address; yours differs.)

`receive` and `balance`:

```bash
kestrel receive
kestrel balance
```

```text
  Kestrel · DEVNET

  ── Receive ───────────────────────────────────────────────

  Address  k1q8 64fx ff0n veyk n5pw ym5x gxxq lmr8
           vlg4 c0ka wk65 xl36 yvlq 00sq zat2 a

  (a QR code)

  Copied, if your terminal allows it.

  Kestrel · DEVNET

  ── Balance ───────────────────────────────────────────────

  Balance  0.00 KSTL
  Block    31
```

## 4. Terminal 3: a funded wallet sends to you

The devnet's genesis funds the published test phrase's account 0. Restore it in a second `HOME`, using the copy command `devnet init` printed:

```bash
export PATH=$PWD/target/release:$PATH
you=$HOME
export HOME=$(mktemp -d)
mkdir -p "$HOME/.kestrel" && cp "$you/.kestrel/devnet" "$HOME/.kestrel/"
printf '%s\n' "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art" n | kestrel wallet restore
kestrel send 25 <your address>
```

Paste the address as `receive` shows it; the spaces are fine. `send` shows what it will do before asking:

```text
  Kestrel · DEVNET

  ── Send ──────────────────────────────────────────────────

  To      k1q8 64fx ff0n veyk n5pw ym5x gxxq lmr8
          vlg4 c0ka wk65 xl36 yvlq 00sq zat2 a
  Amount  25.00 KSTL
  Fee      0.03414 KSTL

  › Send? [y/n] y

  ✓ Finalized in 0.4 s
```

`✓` means the payment's receipt was verified on a finalized block and saved. The first payment to a new account pays for creating it.

## 5. Terminal 2: you see it, and send some back

```bash
kestrel balance
kestrel send 1.5 k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p3
kestrel balance
kestrel history
```

```text
  Kestrel · DEVNET

  ── Balance ───────────────────────────────────────────────

  Balance  25.00 KSTL
  Block    59

  Kestrel · DEVNET

  ── Send ──────────────────────────────────────────────────

  To      k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6
          lt7h xgrh aed6 y3rq j7mz unqm rn7p 3
  Amount  1.50 KSTL
  Fee     0.00414 KSTL

  › Send? [y/n] y

  ✓ Finalized in 0.9 s

  Kestrel · DEVNET

  ── Balance ───────────────────────────────────────────────

  Balance  23.49586 KSTL
  Block    97

  Kestrel · DEVNET

  ── History ───────────────────────────────────────────────

  ✓ Sent      1.50 KSTL   fee 0.00414 KSTL
    To    k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6
          lt7h xgrh aed6 y3rq j7mz unqm rn7p 3
    2026-12-16 15:45 UTC · block 88

  Payments to this wallet are not listed yet; your balance
  includes them.
```

`history` re-verifies each saved proof offline. Payments received are listed from M2, which adds a node index for them.

## 6. Also worth showing

```bash
kestrel history --json
kestrel send 1 k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p4   # one character wrong
kestrel help send
```

```text
DEVNET
{"network":"DEVNET","payments":[{"amount":1500000000,"direction":"sent","fee":4140000,"height":88,"status":0,"time_ms":1797435935020,"to":"k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p3","tx":"…","type":1,"verified":true}]}

  Kestrel · DEVNET

  ✗ That is not a valid address (address checksum is
    invalid).
    Check it and try again; nothing was sent.
```

A mistyped address is refused before anything connects.

## Clean up

Ctrl-C in terminal 1, then `rm -rf ~/kestrel-devnet ~/.kestrel/devnet`. Your wallet stays in `~/.kestrel/wallet`; on a new devnet it starts a new, empty history.
