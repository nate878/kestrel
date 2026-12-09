# 0007: Coordinated restart carries keys over; signed reports; chain ID is the genesis hash

Date: 2026-12-08
Status: accepted

## Context

The design restarts a halted chain from a state export with a fresh chain ID and replacement keys. Several details were open:
- which keys must change, and how replacement keys are authenticated;
- how reports are attributed to validators, so that a quorum of reports can be counted;
- how freshness of the chain ID is guaranteed;
- when to stop collecting reports.

## Decision

- **Keys.** Every signature context binds the chain ID, so no old-chain signature can count on the new chain. Healthy keys therefore carry over unchanged, and only retired keys rotate. A retired key's replacement is a standard signed rotation (decision 0006) under the old chain ID. The owner, and then every node importing the genesis, applies the rotations one after another in ascending validator order through the same R1/R2 transition, including the ever-registered check. There is at most one rotation per validator.
- **Reports.** Each validator's report is signed by its authority key under a new role, `authority-restart-report`. That keeps the consensus key to its online roles, votes and the validator handshake.
  - Only members of the halted epoch's frozen committee count toward quorum, each at its frozen weight and only once.
  - Certificates are verified from the release-pinned checkpoint.
  - A report is at most 1 MiB, with at most 8 handoff records, checked before any signature work.
  - Each report carries the ID of the owner's restart declaration, so a report from another restart attempt never counts.
  - Per validator, the highest verified certificate is kept, whatever the arrival order. If a validator's reports carry different rotations, none is applied, and it rotates on the new chain.
- **Rebinding.** Adopting a verified restart genesis rebinds the signer record atomically, in one sync, to the new chain as "no vote yet", and only if the record names the genesis's previous chain. Before rebinding, the node applies the normal start checks to the old chain, so a key that should retire never carries over. It also stores the verified genesis durably first, so recovery after a crash between the two writes is idempotent. After that, the node refuses to start on the old chain, and it does so without retiring the key. Journal partitions carry the full chain ID.
- **Chain ID.** Every chain's ID is `SHA-256("KESTREL-CHAIN-ID" ‖ genesis_body)`, restart or not. A restart genesis contains the previous chain ID, so its ID is always fresh.
- **Collection.** It ends when every operator has reported or 48 h have passed (a testnet default), and never before reports holding a quorum of weight are in. The export point is the highest valid finality certificate.
- **Resume.** The new chain resumes by ordinary consensus.

## Alternatives considered

- **Replace every key:** rejected; the chain ID already fences old signatures, so forcing every operator through offline signing buys no safety.
- **Unsigned, self-verifying reports:** rejected; a quorum of reports cannot be counted without knowing who sent each one.
- **Sign reports with the consensus key:** rejected; retired keys cannot sign, so retired validators would still need the authority key.
- **Rebind on first vote:** rejected; it left the new chain's first epoch without a missing-journal check.
- **Owner-chosen chain ID:** rejected; it relies on the owner to avoid reuse.
- **Wait for every operator:** rejected; one absent operator could block recovery indefinitely.

## Consequences

Every operator makes one offline signature per restart. Authority keys now sign rotations and restart reports (design and the signer crate's rules updated). A retired key that its operator fails to rotate stays in the committee as offline weight, and the owner sees that before publishing. A block finalized after the export point and known to no reporter is lost (documented).
