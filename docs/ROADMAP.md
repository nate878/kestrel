# Roadmap

The order of work from 2026-12-21 (decision 0055). Current state: `docs/STATUS.md`. Sizes are rough estimates in pull requests of about 400 lines of logic each. Each milestone still starts only with the owner's approval.

Milestone names are the design plan's (`docs/design/kestrel-testnet-plan.md`, Build plan). **The order differs in one place:** M6 (batch spreading) comes before M5 (public testnet). The design plan lists it after M5, but already allows it "before a wider public push".

## Step 0: Dev setup (done with #128 and #129)

- **Goal:** a short status page, a roadmap, and a Claude Code setup tuned for Opus 5.6.
- **PRs, in order:**
  1. Split STATUS, add this roadmap and decision 0055.
  2. Tune `CLAUDE.md`, the `kestrel-dev` skill, the hooks, a reviewer agent and `scripts/codex-review.sh`.
- **Out of scope:** Rust code and spec rules.
- **Exit check:** both merged; a new session starts from STATUS and this page alone.
- **Size:** 2 PRs, docs and tooling.

## Step 1: Finish M1 (local devnet)

- **Goal:** M1 closed with a green nightly run and real measurements.
- **PRs, in order:**
  1. The nightly run. `m1_stall_recover`: a fault in the check, fixed in #130 (decision 0056). The 12 scenarios behind it had not run since; run locally, `t10_t11_n13` and `t10_t11_n13_long` missed the 500 ms payment bar, now 600 ms at 13 validators (owner; decision 0058). The set did not fit one CI machine: #133 splits it across six (STATUS, "Nightly long simulations").
  2. Byte-based queue limits. **Closed 2026-12-22:** declined for now (decision 0057); network C2 stays as it is.
  3. PR 10a to 10f (#115 to #121: loopback test, send speed, install, macOS, CLI). **Merged 2026-12-21.**
  4. PR 10, real-process characterization at n = 7 and 13: real crypto, execution, storage and transport, first-time senders included, and one sync with a handover. Report CPU per core, memory (peak and steady), finality, payment p50 and upload against 4 cores, 8 GB and 50 Mbps. Count block fetches in healthy runs (decision 0059). Decision 0042's two ways to cut certification cost are measured here before any code. **Done (#134).**
  5. Tag M1 and report the production line count.
- **Out of scope:** internet networking, new wallet features, batch spreading.
- **Exit check:** the nightly run passes with every scenario run, except the local-only one in STATUS; the n = 7 and n = 13 results table is in PR 10; the `m1` tag exists.
- **Size:** about 4 PRs left.

## Step 2: M2, friends testnet

- **Goal:** a fixed set of friends runs validators from home, and people pay each other.
- **PRs, in order:**
  1. M2 PR 1a to 1f (#122 to #127: internet devnet, port mapping, wallet move, faucet, validator move, guide). **Merged 2026-12-21.** Left: the guide's run on the owner's PC and MacBook.
  2. The F1/O1 signer guard, designed together with provisioning on a validator's own machine, where the key is bound in a later process (signer spec, Scope). Spec first.
  3. Provisioning on a validator's own machine, and `kestrel validator setup`, which also measures the store writer (decision 0042).
  4. The hybrid post-quantum handshake (S3). Parked until Commonware releases #6030 and #6031; the latest release is still v2026.11.0. Spec review, the pin bump in its own PR, then the code. It replaces the devnet's classical exception.
  5. One public node, with admission of any wallet, the recent-receipt account index and incoming payments in `history` (decisions 0052, 0054).
  6. A relay for home connections behind carrier-grade NAT, which port mapping cannot reach. Spec first.
  7. The measurements on friends' home links and machines: the rest of spikes S1 and S5. S1 brings shard pacing, which re-enables `t9_votes_keep_flowing`, and the measurements still missing from T10 and T11.
  8. The operator note: balances may be reset, never restore or clone a validator, never edit its data folder.
  9. A syncing start in `kestrel node start`, for a validator that lost its stores but kept its signer record and vote journal (decision 0053, D-5). Several 30-minute starts are acceptable in M2 (decision 0060, D-3).
  10. Fewer disk writes per payment, measured before any code (decision 0060, D-1). Then sync serve times are measured again (decision 0061).
- **Out of scope:** staking, committee changes, the updater, public sign-up.
- **Exit check:** at least 4 validators on different home networks finalize for a week over the hybrid handshake; a new wallet gets faucet funds and pays another with a verified receipt; a power cut and a restart cause no double vote.
- **Size:** about 14 to 18 PRs left.

## Step 3: M3, staking

- **Goal:** anyone holding KSTL can delegate, and misbehaviour costs stake.
- **PRs, in order:**
  1. The staking spec: supply and rewards, epochs of about one day although block intervals vary, historical stake liability, F2's evidence rule.
  2. The epoch driver and committee handoffs, with consensus T7 (epoch boundary) and the wallet's handoff and catch-up (wallet-trust E3, E5).
  3. Delegation and unbonding.
  4. Commission and rewards.
  5. Slashing with F2 fork evidence across views; retiring a key that evidence names (signer K4).
  6. `kestrel validator rotate-key`, with K6's record tests turned into tests of the command (decision 0040).
  7. The bound on the history pins' yearly growth, once the epoch length is set (storage R3).
- **Out of scope:** checkpoints, the trust window and trust updates (decision 0055).
- **Exit check:** the committee changes daily for a week on the friends testnet; the simulation slashes a fork across two views; F2 is closed.
- **Size:** about 15 to 20 PRs.

## Step 4: M4, operations

- **Goal:** the network can be upgraded, and stopped and restarted, safely.
- **PRs, in order:**
  1. Feature gates.
  2. Signed reproducible releases.
  3. The updater.
  4. Coordinated restart (spec from decision 0007's inputs), then a halt-and-restart drill.
- **Out of scope:** trust-update tooling (decision 0055).
- **Exit check:** two machines build the same release byte for byte; the friends testnet passes one gated upgrade and one drill.
- **Size:** about 8 to 10 PRs.

## Step 5: M6, batch spreading and smaller payment signatures

- **Goal:** more payments on the same home upload.
- **Starts when** real traffic regularly passes about 150 payments a second.
- **PRs, in order:**
  1. The batch-spreading spec and its own review, then the code.
  2. A spec and a scheme for smaller payment signatures (the reserved transaction slot), then the code.
- **Out of scope:** Falcon votes, larger committees.
- **Exit check:** about 1,000 payments a second at n = 7 within 50 Mbps of upload, with S1's fault runs still passing.
- **Size:** about 10 to 15 PRs.

## Step 6: M5, public testnet

- **Goal:** anyone can join with `kestrel validator setup`.
- **Starts after** the outside review of the signer, the consensus patches and the handshake.
- **PRs, in order:**
  1. Close F1 and F6; reassess O1, with proof of possession and duplicate-key detection (decisions 0005, 0006); measure store throughput again.
  2. Fixes from the outside review.
  3. Seven-day history and the phrase restore (wallet-trust RT1–RT6).
  4. Several public nodes and the full guides.
  5. Faster state sync, required before the public testnet: today a week of a busy chain is estimated at about 4 hours, over several 30-minute starts (decision 0060, D-3).
- **Out of scope:** mainnet, contracts.
- **Exit check:** no open High from the review; F1, F2 and F6 closed; a stranger joins as a validator from the guide alone.
- **Size:** about 8 to 12 PRs, plus the review's fixes.

## Later, not scheduled

- Falcon votes.
- The opt-in trust window, checkpoints and trust updates for the wallet (decision 0055).
- Token creation.
- Contracts.
- M7, the mainnet crypto checkpoint, about a year after M5.

## Out of scope at start

- Rotating 1,000-seat committees.
- A design for 20,000 validators.
- The wallet's trust-window and checkpoint work.

Today's limits stay until real load says otherwise: 19 consensus peers (network spec) and committees of at most 127 members (consensus W1).
