# Fuzzing

cargo-fuzz targets for every Kestrel wire format, outside the main workspace. They need a nightly toolchain and run in the nightly CI workflow.

There are no targets yet. The first arrives with the first encoding in `kestrel-protocol`: `cargo fuzz add <format>`.
