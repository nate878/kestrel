# Fuzzing

cargo-fuzz targets for every Kestrel wire format, outside the main workspace. They need a nightly toolchain and run in the nightly CI workflow, which builds every target first and fails if any target does not build or does not fuzz. Run them locally with `cargo +nightly fuzz run --target x86_64-unknown-linux-gnu <target>`: a cargo-fuzz installed as a musl binary otherwise builds for musl, where the sanitizers cannot link.

Targets:

- `crypto_composite_verify`: arbitrary key, signature, context and message bytes through the composite decoders and `Verify` (crypto spec, Failure handling).
- `crypto_address_decode`: arbitrary strings through the address decoder; any accepted string must be the canonical encoding (crypto spec A2).
- `consensus_certificate_decode`: arbitrary bytes through the certificate decoder for a committee of 1 to 128; it must stay within n signatures, and any accepted input must re-encode to itself (consensus spec V7).
- `fuzz_state_proof`: arbitrary bytes through the wallet's state-proof decoder; any accepted input must re-encode to itself, and is verified against its own scheme-1 root (wallet-trust B1, S1).
- `fuzz_receipt_proof`: arbitrary bytes through the wallet's receipt-proof decoder; any accepted input must re-encode to itself, and is verified against its own header and, for kind 1, an anchor matching its `anchor_digest` and `mmr_leaves` (wallet-trust B1, H1).
- `consensus_vote_decode`: arbitrary bytes through Commonware's Simplex vote decoder with Kestrel's scheme; any accepted input must re-encode to itself (consensus spec V7).

Add one per wire format with `cargo fuzz add <format>`, and give it seeds in `seed_corpus.py`.

Seeds: before each nightly run, `seed_corpus.py` writes the valid inputs of the published vectors into `corpus/<target>/` (ignored by git), so each target starts past its decoder's first checks. The script fails if a listed target has no seeds or a seed entry names no target. Run it locally from `fuzz/` with `python3 -I seed_corpus.py $(cargo +nightly fuzz list)`.
