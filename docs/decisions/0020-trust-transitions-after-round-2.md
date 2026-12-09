# 0020: Rechecked trust transitions, key-change suspension and durable revocations

Date: 2026-12-08
Status: accepted

## Context

Codex round 2 on the wallet-trust spec found four High gaps:
- an expired wallet could adopt a checkpoint that was itself outside the window;
- usability was checked once, not at each transition or output;
- "Received ✓" did not require a successful transfer;
- a revocation written by one Metadata sync could be lost if the newer copy were later damaged.

It also found that replacing the checkpoint key left trust established through the old key in place. Decision 0017 suspended anchors only on R's revocation.

## Decision

- **Kept from 0017:** the trust-update formats and sequence ranges from 0012; R's pre-signed revocation; network state that survives chain resets; the revoked set; `generation` precedence for binary pins.
- **Origin** is the fingerprint of the checkpoint key behind an anchor, zero if the anchor is rooted in the binary.
- **Any change of checkpoint key** suspends the anchors rooted in the old key: replacement by action 1, or clearing by R's revocation. The old key joins the revoked set.
- **Adoption** of a checkpoint needs no usable anchor, and the checkpoint itself must be within the window. Recorded checkpoints, used only for conflict checks, are kept separate from adopted ones.
- **Rechecks.** Usability is rechecked with a fresh clock read before every trust transition and every verified current-state output.
- **Received ✓** needs `status = 0` and a transfer, like Sent ✓.
- **Revocation commits** sync the Metadata twice so both copies hold them (the signer spec's K5 pattern). Both copies invalid fails closed.
- **Label.** A nonce advancing without a receipt is labelled "Nonce advanced; payment unconfirmed" (refines 0018's wording).
- Supersedes 0017. Owner direction, 2026-12-08.

## Alternatives considered

- **Suspend only on R's revocation:** a replaced, possibly compromised checkpoint key would keep its anchors.
- **One Metadata sync for revocations:** a later copy failure could silently undo a revocation.

## Consequences

A key change costs wallets rooted in that key a new checkpoint. Revocation commits take one extra sync. Every verified output pays a clock read.
