# 0026: Proof request and reply frames

Date: 2026-12-11
Status: proposed (owner approval pending)

## Context
The node's proof service (S4 PR 3d) answers typed requests, but nothing specified the bytes a wallet sends and receives. B1 bounded only the request, at 128 bytes. A wire format needs a spec and the owner's approval before code (root `CLAUDE.md`).

## Decision
- **One request per frame.** A version byte, a wallet-chosen `id`, the digest of the newest anchor the wallet holds, a kind byte, then the account (state) or the height and receipt index (receipt). The request is a fixed 70 or 50 bytes.
- **One reply per request.** The version, the echoed `id` and a status: proof, `invalid`, `expired` or `busy`.
- **A proof reply** carries the proof in the existing wallet-trust format, then the existing anchor bundle. The node omits the bundle exactly when the request's held digest equals its tip's.
- **Unanswerable frames:** a frame too short to carry an `id`, or of another version, is dropped unanswered.

## Alternatives considered
- **No `id`, one outstanding request per node:** simpler, but a late reply could be taken for the answer to the next request.
- **Always send the bundle:** simpler, but it repeats a finalization of several kilobytes on every request while the tip has not moved.
- **Requests by `tx_id` or by account through the public node's index (RT0):** needed for finding one's receipts. That is a separate lookup with a list-shaped answer, left for its own spec.
- **A length-prefixed or self-describing encoding:** fixed layouts match the existing proof formats and are exact to decode.

## Consequences
- Proofs are fetched by (height, index). The wallet must already know where its receipt is, from its own submission or a later receipt-lookup request (not yet specified).
- Decoding at ingress, the vectors and the fuzz targets follow approval (S4 PR 3e).
- Revisit when the receipt-lookup request is specified, or if a second reply version is needed.
