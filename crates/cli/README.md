# kestrel-cli

Owns the `kestrel` binary and its output style.

**Spec:** None; it presents the other crates.

## Public interface

- `kestrel node start <DIR> <INDEX>` (network D2): runs node INDEX of the devnet in DIR until it must stop; prints its committed height every 10 s and, on stopping, why. It exits non-zero.

## Invariants

- The binary holds no protocol logic of its own.
