# Devnet over the internet: PC + MacBook validators

These are the exact steps for a four-validator devnet with three validators on a PC and one on a MacBook, connected over the internet. Test keys only: the devnet's accounts come from a published phrase, and its validator keys are for this devnet alone.

Three validators sit on the PC so the chain keeps finalizing while the MacBook sleeps: four validators tolerate one being away (network D1; consensus n ≥ 3f + 1). Port mapping is automatic (network D5). Forwarding ports by hand is the last resort, in [When something is wrong](#when-something-is-wrong).

## 0. Both machines: the same build

On the PC and on the MacBook, from the same commit of this repository:

```bash
git checkout <the same commit on both>
scripts/install.sh
```

Open a new terminal afterwards. Every output starts with `◆ Kestrel · DEVNET`.

## 1. Each machine's address

The PC and the MacBook each need an IPv4 address the other can reach:

- **On different networks** (the usual case, such as home and elsewhere): each machine's public IPv4 address. Find it on the router's status page, or with `curl -4 https://ifconfig.me` (an outside service). Below, `PC_IP` and `MAC_IP`.
- **On the same home network:** each machine's local address instead. On the PC, `ip -4 addr`; on the Mac, `ipconfig getifaddr en0`. No port mapping is needed then.

Host names are not supported yet: give IPv4 addresses (decision 0054).

## 2. PC: create the devnet

```bash
kestrel devnet init ~/kestrel-devnet --validators 4 \
  --host PC_IP:30000 --host PC_IP:30002 --host PC_IP:30004 --host MAC_IP:30000
```

Node i uses its port and the next one: the PC's nodes use 30000–30005, the MacBook's 30000–30001.

## 3. PC: export the MacBook's validator and wallet access

```bash
kestrel devnet export 3 ~/node-3.kestrel-devnet
kestrel devnet export --wallet ~/mac.kestrel-devnet
```

The first command moves validator 3: from now on it never starts on the PC (`node start` refuses it). The second gives the MacBook's wallet its own client key (client 2). Neither file holds your wallet's words.

Move both files to the MacBook yourself (AirDrop or a USB stick, not a shared or synced folder). Each holds a key.

## 4. MacBook: import them, then delete the files

```bash
kestrel devnet import ~/node-3.kestrel-devnet ~/kestrel-node-3
kestrel devnet import ~/mac.kestrel-devnet ~/kestrel-devnet
rm ~/node-3.kestrel-devnet ~/mac.kestrel-devnet
```

Import the validator file **once**: a second copy of the same validator would vote twice. Then delete the file from the PC too.

## 5. Start the validators

On the PC, one terminal for each, or in the background:

```bash
kestrel node start ~/kestrel-devnet 0
kestrel node start ~/kestrel-devnet 1
kestrel node start ~/kestrel-devnet 2
```

On the MacBook:

```bash
kestrel node start ~/kestrel-node-3 3
```

On macOS, allow incoming connections when the firewall asks.

Each node maps its own ports on its router once it runs, and its log says how, for example `node 3: ports 30000 and 30001 mapped by UPnP at MAC_IP`. A forward you made by hand for those ports is used and left alone. When the node stops on Ctrl-C, it removes the mappings it made.

## 6. Check from each side

```bash
kestrel node check ~/kestrel-devnet 0     # on the PC
kestrel node check ~/kestrel-node-3 3     # on the MacBook
```

Each check prints the router's public address and what it means, then one line per port of every other node. `✔ Node 3 at MAC_IP:30000 reachable`, printed on the PC, proves the MacBook is reachable from the internet. The MacBook's lines prove the same for the PC.

## 7. Wallets

On the PC:

```bash
kestrel wallet create          # or: kestrel wallet restore
kestrel faucet 100
kestrel status
```

On the MacBook:

```bash
kestrel wallet create
kestrel faucet 50
kestrel receive                # an address to send to from the PC
```

Then `kestrel send` on either machine. Both wallets run at the same time: they use different client keys.

## When something is wrong

`kestrel node check` says what to do. In order:

- **"The router answered neither NAT-PMP nor UPnP".** Turn on UPnP (sometimes "UPnP IGD") or NAT-PMP in the router's settings, then restart the node.
- **"Another router sits between this one and the internet".** Turn on UPnP on the outer router as well, or set the inner router to bridge mode.
- **"Your provider shares one public address" (carrier-grade NAT).** No mapping can help. A relay comes later. Until then, run that validator where there is a public IPv4 address.
- **The PC's own nodes show `✗` in the PC's check.** The PC's three validators reach one another at the PC's public address, which needs the router's "NAT loopback" (hairpinning). Most routers do this. If yours doesn't, put the MacBook's validator on the PC's network and use local addresses (step 1).
- **Last resort: forward the ports by hand.** On the router, forward TCP ports 30000–30005 to the PC's local address and 30000–30001 to the MacBook's. Kestrel uses such forwards as they are and never removes them.

## Stopping and starting again

Ctrl-C stops a node. `kestrel node start` with the same directory and index starts it again; it catches up with the others. The MacBook can sleep: the PC's three validators keep finalizing, and node 3 catches up when it wakes.

A new devnet means steps 2–5 again: the old one's keys and files are not reused.

### If a validator loses its data

A validator that lost its blocks and state can copy them from the others. **`kestrel node start` cannot do this yet:** it stops when they are missing. That comes with the friends testnet (`docs/ROADMAP.md`, step 2). When it does, expect this:

- **It takes several starts.** Each start syncs for at most 30 minutes, then stops with a sync error. Start it again: each restart resumes from what is already stored. Nothing is lost.
- **How long:** about 4 hours for a week of a busy chain's blocks, and at least 50 minutes for a million accounts. Both are estimates from short syncs.
- **Never delete a validator's files to start over, and never restore them from a backup.** Its folder also holds the record of its votes. Without that record it must not vote again with the same key.
