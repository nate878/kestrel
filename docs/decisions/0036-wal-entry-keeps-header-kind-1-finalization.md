# 0036: The WAL entry keeps the header; a synced entry carries X's finalization

Date: 2026-12-13
Status: accepted (owner, 2026-12-13: "2c2 as decided (keep header; kind 1 gains X's finalization)")

## Context
S4's provisional WAL entry was `(kind, header bytes, changes, receipts)` (storage O-S4). The execution spec's note proposed that a kind-0 entry carry the whole block's bytes instead of its header. Decision 0034 then made the WAL hold only the finalized block being committed. Marshal owns blocks and their durability, finalized or not (process rule 5). Restart reads only h's header, changes and receipts (storage G4). A synced boundary entry (storage Y5) must also give Simplex and marshal a start after the handover (execution AP6). Until 2c2 it held no finalization.

## Decision
- **The entry** is `(kind u8, header bytes, changes, receipts, finalization bytes)` in CW's codec (execution spec, WAL entry).
- **Kind 0** keeps the header, not the block bytes, and has an empty finalization.
- **Kind 1** holds X's header and receipts, no changes, and X's verified finalization. Its coded commitment must name X's header digest. `Handover::finish` refuses any other finalization before writing anything. Restart treats a mismatch as corruption, as decision 0034 requires.
- **One owner for the bound.** `FINALIZATION_MAX` (315,627 bytes) and the reader of the block a finalization names live once, in `kestrel-consensus`. The store and the wallet use them from there.
- **The protocol's block bounds** replace the provisional ones: `MAX_RECEIPTS` = `MAX_TXS` + 1 = 393, and a WAL entry of at most 2 × `BLOCK_MAX`.

## Alternatives considered
- **Block bytes in kind 0:** it copies data that marshal already keeps durable, and restart does not need it. It is rejected under process rule 5, one owner per data.
- **The finalization only in marshal's store:** a node that has just handed over has no marshal history at X. The store would then give Simplex nothing to start from (AP6).

## Consequences
- The configuration ID changes: the entry's layout and its bounds are in it. A data directory written before 2c2 refuses to open, as the storage spec's Q1 already requires.
- A kind-1 entry grows by at most 315,627 bytes. It lives only until G2 step 5 prunes it, two commits after X.
- The store does not verify the finalization's signatures. The node verified it before the handover (Y5), so the store only checks that it is well formed and names X.
