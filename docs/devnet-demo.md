# Devnet demo: the wallet on a local devnet

The exact commands, from a clean checkout, for a four-validator devnet on this PC and the wallet against it. Test keys only: the devnet's accounts come from a published phrase.

The sample output is from a run on 2026-12-16 (branch `m1/pr9c3-wallet-commands`, release build, n = 4, the load client running). Heights, times, fees and transaction IDs will differ; addresses made by `wallet create` are new each time.

## 1. Build (once)

```bash
cargo build -p kestrel-cli --release --locked --features devnet
export PATH=$PWD/target/release:$PATH
```

The `devnet` feature makes this a devnet build: every output starts with `DEVNET`. A release build has no chain yet and refuses the wallet's chain commands.

## 2. Terminal 1: start the devnet

```bash
scripts/devnet.sh 4 ~/kestrel-devnet
```

```text
DEVNET
Created a devnet of 4 validators in /home/you/kestrel-devnet.
It is now this machine's current devnet. For a wallet in a second HOME (here $B), copy it:
  mkdir -p "$B/.kestrel" && cp /home/you/.kestrel/devnet "$B/.kestrel/"
Start node i with: kestrel node start /home/you/kestrel-devnet <i>
devnet: 4 nodes and the load client running from /home/you/kestrel-devnet (logs in /home/you/kestrel-devnet/logs); Ctrl-C stops them.
```

Leave it running. Ctrl-C stops every node; running the same line again restarts the same devnet.

## 3. Terminal 2: your wallet

```bash
export PATH=$PWD/target/release:$PATH
kestrel wallet create
```

It shows 24 words once, on the terminal only, clears the screen, asks for three of them back, offers a separate recovery phrase, then asks for a passphrase twice:

```text
DEVNET

Write down the 24 words of your wallet, in order.
They are shown only now. Anyone who has them can spend from this wallet.

   1. ……          2. ……          3. ……          4. ……
   …
Press Enter when you have written them down.
Word 3:
Word 11:
Word 19:

Create a separate recovery phrase? It can take the account back if your 24 words are lost or stolen. [y/n] n
Passphrase for this wallet:
The same passphrase again:
DEVNET
Wallet created.
Your address:
  k1qt u2fe jmkf 6p4h xuzp 20vv tscv x0pp h77t qwcp r5ze f0v6 t6na w0s2 53rq s
```

(The sample run's address; yours differs.)

`receive` and `balance` need no passphrase:

```bash
kestrel receive
kestrel balance
```

```text
DEVNET
Your address
  k1qt u2fe jmkf 6p4h xuzp 20vv tscv x0pp h77t qwcp r5ze f0v6 t6na w0s2 53rq s
  (a QR code, and "Copied, if your terminal allows it.", on a terminal)
DEVNET
Balance  0.00 KSTL
```

## 4. Terminal 3: a funded wallet sends to you

The devnet's genesis funds the published test phrase's account 0. Restore it in a second `HOME`, using the copy command `devnet init` printed:

```bash
export PATH=$PWD/target/release:$PATH
you=$HOME
export HOME=$(mktemp -d)
mkdir -p "$HOME/.kestrel" && cp "$you/.kestrel/devnet" "$HOME/.kestrel/"
printf '%s\n' "abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon abandon art" n pass pass | kestrel wallet restore
kestrel send 25 <your address>
```

Paste the address as `receive` shows it; the spaces are fine. `send` asks for the passphrase (`pass`) and shows what it will do before asking:

```text
DEVNET
Passphrase:
To      k1qt u2fe jmkf 6p4h xuzp 20vv tscv x0pp h77t qwcp r5ze f0v6 t6na w0s2 53rq s
Amount  25.00 KSTL
Fee      0.03414 KSTL
Send? [y/n] y
✓ Finalized in 0.3 s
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
DEVNET
Balance  25.00 KSTL
DEVNET
Passphrase:
To      k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3
Amount  1.50 KSTL
Fee     0.00414 KSTL
Send? [y/n] y
✓ Finalized in 0.3 s
DEVNET
Balance  23.49586 KSTL
DEVNET
2026-12-16 15:09 UTC  Sent ✓      1.50 KSTL   fee 0.00414 KSTL
  to k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3

Payments to this wallet are not listed yet; your balance includes them.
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
{"network":"DEVNET","payments":[{"amount":1500000000,"direction":"sent","fee":4140000,"height":161,"status":0,"time_ms":1797433777020,"to":"k1q7sl3gcsrpcyle0t66x00q0p0gz6u6lt7hxgrhaed6y3rqj7mzunqmrn7p3","tx":"e1d2010e…","verified":true}]}
DEVNET
That is not a valid address (address checksum is invalid). Check it and try again; nothing was sent.
```

A mistyped address is refused before anything connects.

## Clean up

Ctrl-C in terminal 1, then `rm -rf ~/kestrel-devnet ~/.kestrel/devnet`. Your wallet stays in `~/.kestrel/wallet`; on a new devnet it starts a new, empty history.
