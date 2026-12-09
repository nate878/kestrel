# Fuzzing

cargo-fuzz targets for every Kestrel wire format, outside the main workspace. They need a nightly toolchain and run in the nightly CI workflow.

Targets:

- `crypto_composite_verify`: arbitrary key, signature, context and message bytes through the composite decoders and `Verify` (crypto spec, Failure handling).
- `crypto_address_decode`: arbitrary strings through the address decoder; any accepted string must be the canonical encoding (crypto spec A2).

Add one per wire format with `cargo fuzz add <format>`.
