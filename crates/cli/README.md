# kestrel-cli

Owns the `kestrel` binary and its output style.

**Spec:** None; it presents the other crates.

## Public interface

- `kestrel devnet init <DIR> --validators <N>` (network D1, D2): a new devnet of N validators (4, 7, 10, 13, 16 or 19) in DIR, which must not exist. Init creates DIR itself with one exclusive, owner-only `mkdir`, writes `init-unfinished` in it first and removes it last; nothing loads a directory holding that marker, and an interrupted init is removed by hand. Each node's signer record is provisioned in its own runtime (signer K7), the genesis is built from the exported public keys, each record is bound to the genesis's chain (K8), and each node's stores are created. It writes `devnet.json`, `genesis`, `node-<i>/` and `clients/client-<k>.key` (4 fresh client keys, owner-only files). The genesis funds the published test phrase's accounts 0–64 (crypto `kdf.json`): account 0 is the wallets', 1–64 the load's. Node i listens on 127.0.0.1 ports 30000 + i (consensus) and 31000 + i (ingress).
- `kestrel devnet load <DIR>` (hidden; plan Task 8): the load client. Over client 0's ingress link it sends 300 transfers a second from accounts 1–64 to every node (network T1), learning each account's committed nonce and `recent` (the lowest live node's tip) from state proofs, and prints the transfers committed every 10 s. It checks each proof only against the replying node's header: it is a load generator, not a wallet.
- `scripts/devnet.sh n dir` (network D3) runs `init` if `dir` is missing, then n nodes and the load client, logging to `dir/logs/`; it stops them all on exit. `scripts/devnet-smoke.sh` is CI's `devnet_smoke`.
- `kestrel node start <DIR> <INDEX>` (network D2): runs node INDEX of the devnet in DIR until it must stop; prints its committed height every 10 s and, on stopping, why. It exits non-zero.

## Invariants

- The binary holds no protocol logic of its own.
- No command takes or prints a secret key: consensus keys are drawn inside signer records, and client keys are written only to their owner-only files.
- The devnet's account keys come from a published phrase: test balances only.
