#!/usr/bin/env python3
"""Writes each fuzz target's seed inputs into fuzz/corpus/<target>/ from the published vectors.

Nightly runs this before fuzzing, so every target starts from inputs its decoder accepts. No seed
files are checked in: they are rebuilt from the vectors each run. Every target the fuzz crate
lists must have seeds in SEEDS, and every entry must name a listed target, so a new target fails
the job until it is given seeds.

Usage: python3 -I seed_corpus.py <target>...   (writes under fuzz/corpus/, from any directory)
"""

import hashlib
import json
import pathlib
import sys

ROOT = pathlib.Path(__file__).resolve().parent.parent


def vector(path):
    with open(ROOT / path, encoding="utf-8") as f:
        return json.load(f)


unhex = bytes.fromhex


def varint_len(b, at):
    """The length of the LEB128 varint at b[at] (Commonware's UInt)."""
    n = 0
    while b[at + n] & 0x80:
        n += 1
    return n + 1


def certificate_seed(path):
    """The certificate inside a published finalization, after the target's committee-size byte.

    A finalization is its proposal (epoch, view and parent view as varints, then a 32-byte
    payload) followed by the certificate.
    """
    v = vector(path)
    fin = unhex(v["finalization"])
    at = 0
    for _ in range(3):
        at += varint_len(fin, at)
    at += 32
    return bytes([len(v["committee"]) - 1]) + fin[at:]


COMPOSITE_ROLES = ["Tx", "Vote", "Handshake", "PaymentRequest"]


def composite_frame(role, chain_id, pk, sig, msg):
    """The target's framing: role ‖ chain_id ‖ u16 pk_len ‖ pk ‖ u16 sig_len ‖ sig ‖ message."""
    return (
        bytes([COMPOSITE_ROLES.index(role)])
        + chain_id
        + len(pk).to_bytes(2, "big")
        + pk
        + len(sig).to_bytes(2, "big")
        + sig
        + msg
    )


def composite_seeds():
    """The deterministic signatures, and the torsion cases Kestrel accepts (crypto N5), whose
    context is the vote role's with the chain ID as its last 32 bytes."""
    seeds = [
        composite_frame(e["role"], unhex(e["chain_id"]), unhex(e["pk"]), unhex(e["sig"]), unhex(e["msg"]))
        for e in vector("crates/crypto/vectors/composite-deterministic.json")["entries"]
    ]
    t = vector("crates/crypto/vectors/ed25519-torsion.json")
    ctx = unhex(t["ctx"])
    if b"vote" not in ctx:
        sys.exit("seed_corpus: ed25519-torsion.json's context is not the vote role's")
    seeds += [
        composite_frame("Vote", ctx[-32:], unhex(c["pk"]), unhex(c["sig"]), unhex(t["msg"]))
        for c in t["cases"]
        if c["kestrel"] == "accept"
    ]
    return seeds


def block_seeds():
    """The published blocks, and the max_txs recipe's shape: the one-transfer block's transaction
    MAX_TXS times under a CONTEXT_MAX context of 0xc0. Its header is the one-transfer block's,
    since the decoder never checks roots (execution BV1 does), so only its length matches the
    published one."""
    v = vector("crates/protocol/vectors/protocol-block.json")
    blocks = [unhex(b["block"]) for b in v["valid"]]
    one = next(unhex(b["block"]) for b in v["valid"] if b["name"] == "one-transfer")
    header_len = int.from_bytes(one[:2], "big")
    header = one[: 2 + header_len]
    at = 2 + header_len
    at += 2 + int.from_bytes(one[at : at + 2], "big")
    framed_tx = one[at + 4 :]
    count = v["max_txs"]["tx_count"]
    big = header + (1536).to_bytes(2, "big") + b"\xc0" * 1536 + count.to_bytes(4, "big")
    big += framed_tx * count
    if len(big) != v["max_txs"]["bytes"]:
        sys.exit(f"seed_corpus: the max_txs block is {len(big)} bytes, not {v['max_txs']['bytes']}")
    return blocks + [big]


def protocol_genesis():
    v = vector("crates/protocol/vectors/protocol-genesis.json")
    return [unhex(v["genesis"]), unhex(v["small_genesis"])]


# target -> a function giving its seeds.
SEEDS = {
    "consensus_certificate_decode": lambda: [
        certificate_seed(f"crates/consensus/vectors/{name}.json")
        for name in [
            "finalization-accept-exact-quorum",
            "finalization-accept-weight-below-count",
        ]
    ],
    "consensus_vote_decode": lambda: [
        unhex(vector(f"crates/consensus/vectors/vote-{kind}.json")["vote"])
        for kind in ["notarize", "finalize", "nullify"]
    ],
    "crypto_address_decode": lambda: [
        a["address"].encode()
        for a in vector("crates/crypto/vectors/addresses.json")["accounts"]
    ],
    "crypto_composite_verify": composite_seeds,
    # The frames a wallet accepts: requests that name a query, replies with a status.
    "fuzz_proof_reply": lambda: [
        unhex(f["reply"])
        for f in vector("crates/wallet/vectors/proof-frames.json")
        if "status" in f["expect"]
    ],
    "fuzz_proof_request": lambda: [
        unhex(f["request"])
        for f in vector("crates/wallet/vectors/proof-frames.json")
        if "query" in f["expect"]
    ],
    "fuzz_receipt_proof": lambda: [
        unhex(vector(f"crates/wallet/vectors/receipt-proof-{kind}.json")["proof"])
        for kind in ["kind0", "kind1"]
    ],
    "fuzz_state_proof": lambda: [
        unhex(vector(f"crates/wallet/vectors/state-proof-{name}.json")["proof"])
        for name in ["present", "absent-between", "absent-empty", "absent-one-key"]
    ],
    "protocol_block_decode": block_seeds,
    "protocol_genesis_decode": protocol_genesis,
    "protocol_transaction_decode": lambda: [
        unhex(t["tx"])
        for t in vector("crates/protocol/vectors/protocol-transaction.json")["valid"]
    ],
}


def main(targets):
    listed, known = set(targets), set(SEEDS)
    if not listed or listed != known:
        sys.exit(
            f"seed_corpus: targets without an entry: {sorted(listed - known)}; "
            f"entries without a target: {sorted(known - listed)}"
        )
    for target in sorted(listed):
        seeds = SEEDS[target]()
        if not seeds:
            sys.exit(f"seed_corpus: {target} has an entry but no seeds")
        out = ROOT / "fuzz" / "corpus" / target
        out.mkdir(parents=True, exist_ok=True)
        for seed in seeds:
            (out / hashlib.sha256(seed).hexdigest()).write_bytes(seed)
        print(f"{target}: {len(seeds)} seeds")


if __name__ == "__main__":
    main(sys.argv[1:])
