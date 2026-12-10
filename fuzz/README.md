# Fuzzing

cargo-fuzz targets for every Kestrel wire format, outside the main workspace. They need a nightly toolchain and run in the nightly CI workflow.

Targets:

- `crypto_composite_verify`: arbitrary key, signature, context and message bytes through the composite decoders and `Verify` (crypto spec, Failure handling).
- `crypto_address_decode`: arbitrary strings through the address decoder; any accepted string must be the canonical encoding (crypto spec A2).
- `consensus_certificate_decode`: arbitrary bytes through the certificate decoder for a committee of 1 to 128; it must stay within n signatures, and any accepted input must re-encode to itself (consensus spec V7).
- `consensus_vote_decode`: arbitrary bytes through Commonware's Simplex vote decoder with Kestrel's scheme; any accepted input must re-encode to itself (consensus spec V7).

Add one per wire format with `cargo fuzz add <format>`.
