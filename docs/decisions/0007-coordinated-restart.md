# 0007: Coordinated restart replaces every key; chain ID from the genesis hash

Date: 2026-12-08
Status: accepted

## Context

The design restarts a halted chain from a state export with a fresh chain ID and replacement keys. Several details were open: how replacement keys are authenticated, how freshness of the chain ID is guaranteed, and when to stop collecting reports.

## Decision

- **Reports.** Operators report their highest finality certificate, which verifies on its own, together with a standard rotation authorization (decision 0006) for a new key under the old chain ID.
- **Keys.** Every key is replaced, so no key is ever bound to two chains.
- **Chain ID.** The new chain ID is `SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`. The body contains the previous chain ID, so the new ID is always fresh.
- **Collection.** It ends when every operator has reported or 48 h have passed, and never before reports holding a quorum of weight are in. The export point is the highest valid certificate.
- **Resume.** The new chain resumes by ordinary consensus.

## Alternatives considered

- **Keep non-retired keys:** rejected; keys would have to be rebound to a new chain, which needs extra signer-record logic.
- **Owner-chosen chain ID:** rejected; it relies on the owner to avoid reuse.
- **Wait for every operator:** rejected; one absent operator could block recovery indefinitely.

## Consequences

The restart reuses the rotation format and needs no new key type. A block finalized after the export point and known to no reporter is lost (documented). The chain ID derivation must be adopted or superseded by the protocol spec.
