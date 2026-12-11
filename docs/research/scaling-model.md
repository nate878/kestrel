# Research note: per-validator resource model by committee size

Date: 2026-12-10. Status: theoretical model only; no spec, model or code change. All post-quantum, durability and BFT guarantees are assumed unchanged: composite votes, the vote journal before release, quorum > 2/3 of stake with n ≥ 3f + 1, and local certificates (Patch 3).

## Inputs

- **Load:** 300 payments/s of 2.6 KB, in 4 blocks/s, so a block payload B = 195 KB (design, Performance).
- **Coded blocks:** f = ⌊(n − 1)/3⌋. `minimum_shards` k = f + 1 (consensus spec, Patch 1 table), so a piece is B/k. Each validator relays its own piece to n − 1 peers; the leader sends the pieces of its own block (B1, design).
- **Votes:** notarize and finalize, about 2.6 KB each on the wire (a 2,484-byte composite plus the subject), to n − 1 peers. No certificate is broadcast (Patch 3, L1).
- **Certificates** (stored and served to wallets): 8 + ⌈n/8⌉ + 5 + 2,484 × q bytes, with q = ⌊2n/3⌋ + 1 signers at equal weights (consensus spec, Certificate).
- **Committee record:** 19 + 1,354 × n bytes (wallet-trust spec).
- **CPU:** 0.1 ms per composite verification, the design's cautious figure. Verifications per second = 2 × (n − 1) × 4 votes + 300 payments.
- **Targets:** 50 Mbps upload, 100 Mbps download, 4 cores, 8 GB RAM (design, Hardware requirements); a 250 ms view at load; S4's wallet pass bar of under 1 MB for a balance from a 6-day-old checkpoint.

**Calibration against S1 PR 5c** (simulated, 5-minute healthy windows): the model gives 15.3 Mbps of upload at n = 7 and 18.1 Mbps at n = 13. The measured largest per-validator upload was 13.6 and 17.0 Mbps. The model runs 7–12% high, which is conservative. The simulation charged no CPU time, so the CPU and memory rows are untested estimates; M1 measures them end to end.

## Per-validator model at 300 payments/s

| n | 7 | 13 | 19 | 31 | 64 | 127 |
| --- | --- | --- | --- | --- | --- | --- |
| f / k / q | 2 / 3 / 5 | 4 / 5 / 9 | 6 / 7 / 13 | 10 / 11 / 21 | 21 / 22 / 43 | 42 / 43 / 85 |
| Piece of a block | 65 KB | 39 KB | 27.9 KB | 17.7 KB | 8.9 KB | 4.5 KB |
| Upload: piece relays | 12.5 Mbps | 15.0 | 16.1 | 17.0 | 17.9 | 18.3 |
| Upload: votes | 1.0 Mbps | 2.0 | 3.0 | 5.0 | 10.5 | 21.0 |
| **Upload, sustained (incl. the leader's share)** | **15.3 Mbps** | **18.1** | **19.9** | **22.6** | **28.6** ‡ | **39.4** ‡ |
| Leader burst: own block's pieces in the upload left over | 85 ms | 113 ms | 130 ms | 152 ms | 206 ms | **425 ms** † |
| Download, sustained | 13.5 Mbps | 17.0 | 19.0 | 22.0 | 28.4 | 39.3 |
| Composite verifications per second | 348 | 396 | 444 | 540 | 804 | 1,308 |
| CPU for verification (cores) | 0.03 | 0.04 | 0.04 | 0.05 | 0.08 | 0.13 |
| Votes buffered (views v … v + 3, 3 kinds) | 0.2 MB | 0.4 MB | 0.6 MB | 1.0 MB | 2.0 MB | 4.0 MB |
| Quorum certificate | 12.4 KB | 22.4 KB | 32.3 KB | 52.2 KB | 106.8 KB | 211.2 KB |
| Certificates written per day (each block's finalization, kept 1 h) | 4.3 GB | 7.7 | 11.2 | 18.0 | 36.9 | 73.0 |
| Committee record | 9.5 KB | 17.6 KB | 25.8 KB | 42.0 KB | 86.7 KB | 172.0 KB |
| Wallet: balance from a 6-day-old checkpoint (S4 T1) | 0.18 MB | 0.31 MB | 0.45 MB | 0.72 MB | **1.47 MB** † | **2.90 MB** † |

† crosses a target. ‡ crosses S1's own pass bar of 25 Mbps of upload at load (consensus spec T10), though not the 50 Mbps hardware target.

## Where each resource crosses its target

| Resource | Target | Crosses at | Driver |
| --- | --- | --- | --- |
| Sustained upload | 25 Mbps (S1 pass bar) | n ≈ 39 | votes grow linearly with n (0.17 Mbps per peer); piece relays approach 3B × 4/s ≈ 18.7 Mbps |
| Sustained upload | 50 Mbps (hardware) | n ≈ 189 | as above |
| Leader burst | under the 250 ms view | n ≈ 81 | the leader's pieces (about 3B) compete with relays and votes for the upload left over |
| Leader burst | the design's ~100 ms | already at n = 7 to 13 | the design's estimate assumed an otherwise idle uplink |
| Download | 100 Mbps | not within n ≤ 127 | mirrors upload |
| CPU | 4 cores | not within n ≤ 127 for signature checks | 1,308 verifications per second at n = 127 is about 0.13 cores. Execution, QMDB merkleization, erasure coding and hashing are not modelled (M1) |
| Memory | 8 GB | not driven by n | vote buffers stay in megabytes. Memory is driven by state size (the QMDB index, caches) and blocks in flight, which M1 measures |
| Wallet catch-up | 1 MB (S4 pass bar) | n ≈ 44 | each handoff carries a quorum certificate and a committee record, both linear in n |
| Wallet budget | 4 MiB (wallet-trust B2) | n ≈ 184 | as above |

## Sensitivities

- **First-time senders carry their keys:** 3,950-byte transactions instead of 2,600 (S1 PR 5c). If every payment were one, sustained upload would be 22.7 Mbps at n = 7, 26.5 at n = 13 and 49.0 at n = 127. The leader burst at n = 13 grows to 225 ms. M1 measures the real mix.
- **Averages hide peaks.** Every figure here is a per-second average. A leader's second carries its burst on top, and S1 PR 5c showed a 5 Mbps member's votes queueing 5–14 s behind its relays. S1 part 2 measures per-second peaks, leader bursts, vote queueing behind shards, and saturation (`docs/STATUS.md`).
- **Batch spreading (M6)** targets the relay term. **Votes** are the term that grows with n. Past about 40 validators, the vote fan-out, not block spreading, decides whether a home uplink keeps up, and the wallet's catch-up size crosses S4's bar at about the same size.

Reproduce: the formulas above with B = 195 KB, 4 blocks/s and 2.6 KB votes; 1 KB = 1,000 bytes and 1 Mbps = 10⁶ bit/s.
