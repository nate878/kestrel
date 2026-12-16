# M1 PR 9b-1: Codex findings and rulings

## Spec round 1 (of 2): reject, with 1 High, 1 Medium and 2 Lows

| Finding | Ruling |
|---|---|
| H: K1 before the chain check can retire a healthy key, and D2 omits the sync path. | **Fixed:** D2's order is stores and their chain check first, so a wrong genesis stops the node before K1 can retire. Then K1, before either network; then the networks; then the syncing start if the stores were lost; then the engine after AP6. `start_refuses_other_genesis` now checks that the voter's key survives. |
| M: `Random` leaves signing undefined before the chain is set. | **Fixed:** I2 signs exactly I1's message. A `Random` signer signs under the process chain, or under the all-zero chain ID while none is set, which no genesis hashes to. No Kestrel path constructs one. |
| L: two cutoff phrases; B3 has no evidence; B2's bytes differ from plan D-2; CUPS V1 is not pinned. | **Fixed:** "until S3 lands" throughout, and CUPS V1 is named. B3 cites network D1 (fresh keys, and refusal of an existing directory). Plan D-2 now gives B2's layout: ctx(handshake, chain_id), which holds the chain ID and version, plus a suite label of its own. |
| L: repeated rules and stale wait text. | **Fixed:** O-N1 is shortened to a pointer. crypto's `handshake` row notes that the identity is in force from 9b. STATUS's wait text is updated when #105 merges (ledger). |
