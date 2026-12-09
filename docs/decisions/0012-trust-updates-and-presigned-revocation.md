# 0012: Trust updates with a pre-signed revocation of the release key

Date: 2026-12-08
Status: superseded by 0017

## Context

The design makes the release key R able to revoke the checkpoint key C, and lets the backup key B take over only through a revocation signed by R. If R is lost rather than compromised, a live revocation cannot be signed, and B is stranded.

## Decision

- One signed **trust update** format: a sequence number and an action (set the checkpoint key, or revoke R), under the role `trust-update`.
- R signs sequence numbers below 2⁶³. R's revocation has sequence 2⁶³ exactly. B signs only above 2⁶³, after the revocation is accepted.
- R signs its own revocation when it is created, and the owner keeps it offline. This is the OpenPGP revocation-certificate pattern.
- Accepting the revocation also clears C until B sets a new one, so a C that a compromised R installed stops counting.
- A newer binary whose pinned sequence is higher replaces the stored keys.
- The owner approved this on 2026-12-08. It is built in M4 (decision 0015).

## Alternatives considered

- **Live revocation only:** simpler, but losing R strands B and forces a new binary.
- **A full TUF root-rotation scheme:** more machinery than three keys need.

## Consequences

Loss or compromise of R is recoverable without a new binary. A compromised R can at worst trigger the hand-over to B early. The owner must store R's pre-signed revocation as carefully as B.
