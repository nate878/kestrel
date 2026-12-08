# 0007: Coordinated restart carries keys over; chain ID is the genesis hash

Date: 2026-12-08
Status: accepted

## Context

The design restarts a halted chain from a state export with a fresh chain ID and replacement keys. Several details were open: which keys must change, how replacement keys are authenticated, how freshness of the chain ID is guaranteed, and when to stop collecting reports.

## Decision

- **Keys.** Every signature context binds the chain ID, so no old-chain signature can count on the new chain. Healthy keys therefore carry over unchanged, and only retired keys rotate. A retired key's replacement is authorized by a standard rotation authorization (decision 0006) under the old chain ID, included in the operator's report and applied in the new genesis.
- **Rebinding.** A carried-over key's signer record is rebound to the new chain on its first vote. The start check (signer spec K1) accepts the old chain ID only when the new genesis names it as `previous_chain_id`.
- **Chain ID.** Every chain's ID is `SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`, restart or not. A restart genesis contains the previous chain ID, so its ID is always fresh.
- **Collection.** It ends when every operator has reported or 48 h have passed (a testnet default), and never before reports holding a quorum of weight are in. The export point is the highest valid finality certificate.
- **Resume.** The new chain resumes by ordinary consensus.

## Alternatives considered

- **Replace every key:** rejected; the chain ID already fences old signatures, so forcing every operator through offline signing buys no safety.
- **Owner-chosen chain ID:** rejected; it relies on the owner to avoid reuse.
- **Wait for every operator:** rejected; one absent operator could block recovery indefinitely.

## Consequences

Healthy operators only report a certificate and install the release. A retired key that its operator fails to rotate stays in the committee as offline weight, and the owner sees that before publishing. A block finalized after the export point and known to no reporter is lost (documented). The protocol spec adopts the chain ID derivation for every genesis.
