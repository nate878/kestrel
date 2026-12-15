# 0052: the client channels (M1 PR 7)

Date: 2026-12-15
Status: accepted (owner, 2026-12-15): D-1, D-2 and D-3 approved with the PR 7 plan (#99); D-1's admission point added by the owner. D-4 records a mechanism 7a tried and withdrew (for the owner's information)

## Context
PR 7 connects clients to validators: the transaction channel feeds admission (network T2–T5), and the proof channel answers proof requests (storage P1–P6) with the tip's finalization from marshal (Y6). Plan: `docs/superpowers/plans/2026-12-15-m1-pr7-client-channels.md`. Three choices went to the owner with the plan, and one came up while building 7a.

## Decision
- **D-1: clients use a separate ingress network.**
  - A second CW authenticated network, on its own port, carries only the transaction and proof channels. The consensus network tracks only the genesis committee, so CW's own authentication keeps a client off every consensus channel (network PS1).
  - **Why not one network with clients as CW's secondary peers:**
    - Simplex sends votes and certificates to `Recipients::All` (vendored `simplex/actors/voter/actor.rs:398`, `:419`), and secondary peers receive `All` traffic (`commonware-p2p authenticated/lookup/mod.rs`, module docs);
    - CW's p2p resolver also fetches from secondary peers (`commonware-resolver p2p/mod.rs:84`);
    - on the authenticated transport, a frame on a channel the receiver never registered ends the connection (`authenticated/connection.rs:218-223`, `InvalidChannel`).
    Closing these gaps would take a receive filter on each consensus channel and a rewrite of `All` on each consensus sender.
  - **C2** is computed per network: 211,556,352 bytes in all, within 320 MiB. Decision 0033's "needs no second network" concerned C2's bound and still holds; the second network is for PS1.
  - **Who may connect (owner, 2026-12-15):** CW's authenticated p2p accepts only peers it tracks: a known key and, on the real transport, a registered IP (`commonware-p2p authenticated/lookup/actors/listener.rs:253-257`). The ingress network holds at most `CLIENT_PEERS` = 4 clients. In M1 a client joins only by being listed:
    - **the sim:** the run's client keys are tracked on each member's ingress network, and each client tracks the members;
    - **the devnet (PR 9):** `kestrel devnet init` writes up to 4 client keys with their loopback addresses into the configuration (network D1). Validators track them as CW secondary peers (accepted, never dialed), and clients dial the validators.
  - **PR 9** gives each node an ingress port (D1) and runs S3's handshake on both networks (hard rule).
- **D-2: a same-nonce replacement takes effect (execution BP2).** At one nonce, BP2 offers a sender's transactions by tip per byte, highest first, then by arrival: `Order::new` sorts by (nonce, `Priority`) instead of (nonce, arrival). Block validity is unchanged; this is only the leader's order, and the one left over leaves the pool when the sender's nonce passes it (T5). Before this change, a higher-tip replacement changed nothing while the original stayed pooled and valid.
- **D-3: the sim's load client sends over the ingress network (PR 7b).** The sim's direct calls to `Admission::receive` and its per-member verify task are deleted; the node's verifier replaces the task (deleted in 7a). The payment proxy then includes the client's link, and 7b reports T10's figures before and after.
- **D-4 (withdrawn in 7a, Codex round 2): a proof reply over its client's quota is dropped, as CW drops it.** 7a first held such replies until the quota allowed them, since answers released together (a queue drained after a slow store read) lose all but one per client: in `answers_in_flight_bounded`, 62 of 66. Round 1 found that holding them inline stalled every other client (Medium); round 2 found that a held reply could retry without bound while fresher replies took the token (High). Rather than add per-client queues and retry caps, the mechanism is removed: replies go through CW's `send`, which skips a recipient over its rate, as CW's resolver accepts for its own replies. CW throttles a client's requests on the way in (its receive waits for the quota), but drops replies over the quota on the way out, so replies that bunch (a queue drained after a slow read, or answers that take different times) can be lost even for a client that waits for each reply. The client retries, or asks another node (wallet-trust P1). The owner may revisit this for M2's public nodes.
- **The wallet note (owner, 2026-12-15), network T1:** a client sends a new account's payments one at a time until the first, which carries its keys, is committed (decision 0039, D-1). A replacement for that first payment carries the keys too. It replaces an unconfirmed payment with another of the same nonce, never a new nonce, so at most one commits. The replacement must differ in its message (a newer `recent` or a higher tip): an identical message has the same ID, which T2 drops as already verified.

## Alternatives considered
- One network with clients as secondary peers (D-1, above).
- Keeping BP2's arrival order at one nonce (D-2): a replacement would only be a retry for a payment dropped everywhere, and a wallet could not raise its tip to get a stuck payment through.
- Holding proof replies over the client's rate until the quota allows them (D-4, withdrawn): it needs per-client ordering and a retry bound to stay within the hard rule on network input.

## Consequences
- The proof channel serves only from finalizations marshal stores. A tip that marshal finalized only through a later finalization's ancestry, or reached by sync, answers `busy` until a tip with its own finalization is published (Y6).
- In M1 the bundle never carries a committee record: under L = 2⁶³ no header past genesis is terminal. A terminal anchor stays refused by P5's existing check (M3 adds committee records).
- **Open for M2:** how arbitrary wallets reach the chain. Unknown keys cannot connect to CW's authenticated p2p, and 4 slots do not serve a public. The design routes wallets through public nodes, so the questions are how a public node admits unknown wallets, and how public nodes get onto validators' ingress networks. Nothing is built for it in PR 7.
- **Limits of the proof task (Codex 7a round 3, documented, not changed):** marshal answers finalization lookups one at a time in its actor, so a slow archive read delays later bundles; and with 67 answers awaited the task reads no frame, even one needing no lookup, until one completes (CW then drops arrivals). Answering `busy` at saturation instead would change behaviour after the review budget, so it is left to the owner.
