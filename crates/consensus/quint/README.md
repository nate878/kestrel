# Quint model: weighted Simplex with local certificates

`weighted_simplex.qnt` is the small model the consensus spec asks for (`docs/spec/consensus.md`, M1–M5). It checks the committee lemmas behind Patch 1 and Simplex safety when certificates are weighed by stake and assembled locally (Patches 1–3). Liveness and Patch 4 are covered by the simulation suite, not here.

## Instances

| Module | n | Weights | Byzantine | Cap (W1) |
| --- | --- | --- | --- | --- |
| `n4_equal` | 4 | 1, 1, 1, 1 | v4 | holds |
| `n4_skewed` | 4 | 3, 3, 3, 2 | v1 (heaviest; leads view 2) | holds |
| `n7_skewed` | 7 | 4, 4, 4, 4, 3, 3, 3 | v1, v2 (heaviest; v2 leads view 2) | holds |
| `n5_uncapped` | 5 | 5, 1, 1, 1, 1 | v2, v3 | broken (and n ≠ 3f + 1) |
| `n4_too_byzantine` | 4 | 1, 1, 1, 1 | v3, v4 (half) | negative control |

Each instance has three views and two block values per view.

## Running

Quint 0.35.0 (`npm install @informalsystems/quint`), from this directory:

```bash
# Committee lemmas (M1): constant, so one state suffices.
quint run weighted_simplex.qnt --main=n7_skewed --max-samples=1 --max-steps=0 \
  --invariant="UnconditionalLemmas and CapLemmas and ByzBound"

# Safety (M3) with non-vacuity witnesses (M4). Use --max-steps=80 for n7_skewed.
quint run weighted_simplex.qnt --main=n4_equal --seed=0x5151 --max-samples=5000 --max-steps=60 \
  --invariant=Safety --witnesses SomeFinalization FinalizationOverNullified HonestSplit ByzEquivocated

# Negative control: must report a violation.
quint run weighted_simplex.qnt --main=n4_too_byzantine --seed=0x5151 --max-samples=5000 --max-steps=60 \
  --invariant=Safety

# Bounded model checking (Apalache); see the results for how deep it gets.
quint verify weighted_simplex.qnt --main=n4_equal --max-steps=4 --invariant=Safety
```

The step relation lists honest actions more than once, and adds two shortcuts (`byzFollow`: a Byzantine signer copies an honest vote; `catchUp`: one honest node receives every vote signed so far). Both are special cases of existing actions (`byzSign`, repeated `deliver`), so the reachable states are unchanged; they only steer the random simulator into runs that reach finalizations. Ranges are taken over constants and filtered, so Apalache accepts the model. Apalache runs one server at a time: run `quint verify` jobs one after another.

The nightly CI job (`quint-model` in `.github/workflows/nightly.yml`) runs each instance at 100,000 samples, with seed 0x5151 + the run number, and fails if a witness is never reached or the negative control finds no violation.

## Results

2026-12-09, Quint 0.35.0 with the Rust backend, on one 20-core Linux machine. The five runs ran in parallel, one core each. Seed 0x5151 for every run, with a 10-minute cap per instance; every instance finished inside it.

| Instance | Samples | Max steps | Wall time | Result | SomeFinalization | FinalizationOverNullified | HonestSplit | ByzEquivocated |
| --- | --- | --- | --- | --- | --- | --- | --- | --- |
| `n4_equal` | 5,000 | 60 | 178 s | no violation | 769 (15.4%) | 138 (2.8%) | 697 (13.9%) | 3,059 (61.2%) |
| `n4_skewed` | 5,000 | 60 | 191 s | no violation | 1,099 (22.0%) | 163 (3.3%) | 1,474 (29.5%) | 3,332 (66.6%) |
| `n5_uncapped` | 5,000 | 60 | 190 s | no violation | 723 (14.5%) | 86 (1.7%) | 1,122 (22.4%) | 2,630 (52.6%) |
| `n7_skewed` | 5,000 | 80 | 334 s | no violation | 391 (7.8%) | 5 (0.1%) | 2,862 (57.2%) | 3,479 (69.6%) |
| `n4_too_byzantine` | 5,000 cap | 60 | 1 s | violation found (negative control passes) | n/a | n/a | n/a | n/a |

- Committee lemmas (`UnconditionalLemmas and CapLemmas and ByzBound`) hold on all four non-control instances.
- `n7_skewed` runs at 80 steps: at 60 steps it reached no finalization over a nullified view in 300 samples. Its finalization rate is lower because its two Byzantine seats weigh 8 of 25, so honest weight alone (17) meets Q = 17 only when all five honest seats finalize.
- Bounded model checking (`quint verify`, Apalache) works but cannot reach the interesting depth:
  - `Safety` holds to depth 4 on `n4_equal` (26 s) and `n4_skewed` (31 s).
  - At depth 4 the negative control finds no violation, and no finalization is reachable: the shortest finalization takes 7 steps.
  - With `--max-steps=6` on `n4_equal`, step 5 alone ran for over 8 minutes, and the 10-minute cap stopped the run before it finished.
  - The bounded check therefore adds nothing beyond the random runs for these properties.

