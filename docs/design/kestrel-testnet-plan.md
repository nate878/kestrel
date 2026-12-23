# Kestrel Design: Testnet Plan

Dec 8, 2026 · @nate

Kestrel is a post-quantum payments chain for a small community: proven parts only, light enough for a home PC, a polished CLI, and a wallet that verifies everything itself. It runs as a public testnet for about a year while post-quantum cryptography matures, then a crypto checkpoint decides mainnet.

## At a glance

Kestrel trades raw throughput for three things no chain offers together: post-quantum signatures from block one, validators on ordinary home PCs, and a wallet that trusts no server. All figures below are design targets that spike S1 must confirm on real home links.

| Property | Testnet target |
| --- | --- |
| Block finality | \~0.25 s p50 across North America and Europe |
| Payment finality (send to verified) | \~0.4 s |
| Throughput limit | About 300 payments/s at launch on a 50 Mbps home upload; about 1,000/s after the planned batch-spreading upgrade |
| Validators | 4, 7, 10 or 13 at launch (counts of the form 3f+1); cap raisable toward 100 |
| Validator hardware | Home PC: 4+ cores, 8 GB RAM, 150 GB free SSD, 50 Mbps upload (see Performance and hardware requirements) |
| Platforms | Validator: Linux, and Windows through WSL2 on the testnet. CLI wallet: Linux, and native Windows if it needs no Commonware storage |
| User and vote signatures | ML-DSA-44 + Ed25519, both required (hybrid) |
| Recovery keys | SLH-DSA-SHA2-128s, from the same phrase by default (optional separate phrase) |
| Validator links | Commonware handshake extended with X25519 + ML-KEM-768 |
| Addresses | `k1` + Bech32m of a type character and a 32-byte hash, 61 characters, all lowercase |
| Wallet | Verifies finality certificates and state proofs itself; `--trust-node` opt-out |
| Testnet length | About one year, resets allowed; mainnet only after a crypto checkpoint |

## Goals, non-goals and anti-goals

The chain exists so a small community can send each other value on something they understand, can run themselves, and that stays safe against quantum computers.

**Goals**

- Post-quantum from genesis, using only finalized NIST standards, with a clean path to adopt better schemes as they are proven.
- Anyone can run a validator from home with `kestrel validator setup`, without manual networking or key wrangling.
- Payments final in well under a second.
- A beautiful, uncluttered CLI: simple by default, powerful through flags and excellent docs.
- A wallet that verifies what it is told instead of trusting a server.
- Proven components (Commonware, RustCrypto, NIST standards) over home-grown designs; a small, auditable Rust codebase.
- No mid-build redesign: the formats that are hard to change later are fixed before code.

**Non-goals for the testnet year**

- Competing with Solana or Sui on throughput.
- Smart contracts (WASM later), privacy (slot reserved), hardware-wallet signing, desktop or phone apps, macOS validators.
- A fixed mainnet date.

**Anti-goals (failure even if it works)**

- Weakening the one-third Byzantine tolerance (n ≥ 3f+1, quorum above two-thirds of stake) for speed.
- Depending on unfinished cryptography for safety. Unaudited implementations of final standards are acceptable on the testnet with differential testing; an independent audit is required before mainnet.
- Hundreds of thousands of lines of half-working code, or data-center hardware requirements.
- Human-readable names, social recovery, or anything that feels like a scam vector or a trusted middleman.

## Owner decisions

These are settled; the reviewer should challenge them only with evidence that one breaks a goal above.

| Area | Decision | Reason |
| --- | --- | --- |
| Purpose | A payments chain a small community actually uses; testnet for about a year | Lets post-quantum standards and tooling mature before mainnet cryptography is frozen |
| Validators | Home PCs; 4–20 at first | The project's identity; native delegation lets everyone else participate without hardware |
| Throughput | About 300 payments/s at launch on home upload; batch spreading later raises it to about 1,000/s | Post-quantum signatures are \~40× larger than Ed25519; home upload is the bottleneck |
| Signatures | ML-DSA-44 + Ed25519 for payments and votes; SLH-DSA for recovery | Final standards only; Ed25519 guards against a flaw in new math until it is retired |
| Falcon / FN-DSA | Deferred to the mainnet crypto checkpoint | FIPS 206 has no public draft; Rust implementations are pre-standard |
| Signature compression (Aerie, STARKs) | Deferred; transaction slot reserved | Research code, unaudited; a soundness bug would allow forged payments |
| Return of the MAC | Rejected | Its short-MAC protocol needs n ≥ 5f+1; its full-MAC 3f+1 variant at least doubles latency; neither gives public proof of authorization, and colluding validators holding the shared keys could forge payments |
| Block spreading | Commonware's stock erasure-coded block spreading at launch; batch spreading as a planned upgrade | Far above friend-scale demand with no new code; batch spreading (proven by Aptos since 2023) arrives when traffic needs it |
| Wallet | CLI only; verifies everything by default | The standout feature; `--trust-node` for people who opt out |
| Addresses | `k1` Bech32m with a type character and a 32-byte hash, all lowercase | 61 characters; typo-proof checksum; about 2^113 quantum work even against a billion accounts at once |
| Names, social recovery, vault accounts | Rejected | Names feel like a scam vector; social recovery relies on trusted people; vaults dropped for simplicity |
| Privacy | Deferred; operation types reserved | No production post-quantum privacy exists; classical schemes would break under quantum attack |
| Public nodes | Separate from validators; the owner runs 1–2, anyone can add one | Keeps validator IPs private; the wallet verifies, so a node can only go offline, not lie |
| Code | Public from day one, MIT/Apache | Lets anyone check it |
| Platforms | Linux; Windows validators run under WSL2 on the testnet, and native Windows waits for upstream Commonware storage support; the CLI wallet stays native on Windows if it does not need Commonware's storage backend | The owner's and friends' machines; Commonware's tokio storage backend is Unix-only (decision 0008) |
| KSTL | Handed out at genesis, earned by staking, possibly traded later | Supply and reward rate are open (see open questions) |
| Launch validators | Home-friendly floor (50 Mbps upload); limits raised by vote if validators move to fiber or servers | Friends can validate from home; a $9 VPS or fiber would allow about 10× more without code changes |
| Testing | Lean: thorough on safety-critical code, one simulation suite, little elsewhere | Earlier versions drowned in tests nobody could follow |
| Workflow | Spec first; Claude Code builds in small pull requests; Codex reviews; the owner approves and merges | Keeps every change understandable and independently reviewed |
| Recovery keys | Every address commits to a recovery key from its own phrase, or from an optional separate phrase chosen at creation, so even receive-only accounts are covered | No account is stranded if both signature schemes ever fail |
| Fresh checkpoints | Signed by the owner's offline hash-based release key (with a backup key) and shipped in every release | Agreement among public nodes cannot establish trust for a long-offline wallet |
| Old signatures | Not kept by validators after finality; optional archive nodes keep them | Certificates prove history; keeping 2.6 KB per payment forever would swamp home disks |

## Architecture

```
Architecture (diagram in the original doc):
  kestrel CLI wallet  --payments, queries-->  Public nodes (anyone can run one)  --payments-->  Validator set (4-20 home PCs)
  kestrel CLI wallet  <--proofs--             Public nodes                        <--blocks, proofs--  Validator set
  Wallet: holds ML-DSA-44 + Ed25519 keys; checks finality certificates and state proofs itself.
  Public nodes: forward payments to the next leaders; serve blocks, certificates, proofs; can withhold, cannot lie.
  Validator set: Simplex consensus (votes weighted by stake; certificates built locally) | Execution and state
  (execute before finalizing; QMDB with Kestrel's own state root) | Signer (Commonware vote journal; authority key offline)
  | Post-quantum links (X25519 + ML-KEM-768 handshake; only known validator keys).
```

Wallets reach the chain only through public nodes, which forward payments to upcoming leaders and return blocks, certificates and proofs that the wallet checks itself; validator addresses stay inside the validator set.

## Consensus

Kestrel runs Commonware Simplex (pinned at release v2026.11.0, commit `2a4fd93`) with three Kestrel patches at launch and a fourth, batch spreading, planned for later. Safety never depends on timing: lost packets, slow disks or a dead leader can slow the chain but cannot fork it.

| Parameter | Value |
| --- | --- |
| Protocol | Simplex, three rounds, partial synchrony, n ≥ 3f+1 |
| Quorum | More than two-thirds of stake for notarize, nullify and finalize |
| Validator count at launch | 4, 7, 10 or 13 (each wastes no fault tolerance); cap is a parameter, raisable toward 100 |
| Block time under load | 250 ms target |
| Idle behaviour | The leader proposes an empty block every \~2 s; a pending payment triggers a proposal at once (my call; tuned in S1) |
| Leader rotation | A new leader every view at launch; stable-leader terms tested in S1 as an option, not the default |
| Leader timeout | Deadlines start at view entry: the heartbeat plus slack, a later certification deadline, and an inactivity window longer than both; a newly dead leader can cost about 3 s when idle (tuned in S1) |
| Certification step | On: a block is executed before it is finalized |
| Optimistic validation | Off |

**Patch 1 — stake weighting.** Upstream counts validators in several places: vote readiness, certificate assembly, verification and the skip checks. Each epoch freezes an ordered list of unique keys with integer effective weights; for total weight W, the quorum is Q = ⌊2W/3⌋ + 1 for notarize, nullify, finalize, certificate assembly and every verification path, wallets included. Pending and verified votes are weighed separately. The recent-activity skip gate needs Q including the validator itself, an f+1 honest-witness threshold must exceed the Byzantine weight bound, and stable-term skips still need a nullification certificate. Rotation, bitmaps and resource limits may count seats. *(Consensus spec, 2026-12-09: committees are exactly n = 3f + 1 under the cap, so seat counts and weights decide alike and Commonware's count-based sites stay unpatched; see spec W1–W5 and decision 0022.)* Kestrel keeps Commonware's coded verification and certification flow as upstream ships it: a notarize vote follows Commonware's coded checks, while a finalize vote requires the complete block, reconstructed, executed, validated and durably stored. A finalized block is therefore held in full by more than one-third of honest stake whatever the count-based `minimum_shards = f+1` threshold, which only affects how efficiently blocks spread. S1 traces each block through notarization, reconstruction, certification, retention and repair in the pinned code, checking progress under both the seat and the weight fault bounds. The spec aligns with TON's weighted-Simplex proofs, and Commonware's twins harness runs against the patched engine.

**Patch 2 — post-quantum votes.** A new attributable `certificate::Scheme`: each vote is an ML-DSA-44 + Ed25519 hybrid signature (about 2.5 KB), and a certificate is the individual votes plus a signer bitmap. The scheme trait is pluggable, so the voter itself is not forked.

**Patch 3 — local certificates.** Routine certificate broadcasts are suppressed: each validator assembles certificates from votes it has verified. Two paths keep their certificates because a lagging validator may not know what to ask for: the nullify retry still carries its best entry certificate, and validators exchange their certified tips whenever they join or reconnect. *(Consensus spec, 2026-12-09: the tip exchange is a pull, made on each nullify retry through the resolver, with at most one request per node; see spec L3.)* Missing certificates are fetched through Commonware's resolver, and boundary evidence (each epoch's last certificate) is kept. At 20 validators a certificate is about 35 KB, and broadcasting two per block would use about 42 Mbps of a 50 Mbps upload.

**Later — batch spreading.** When real traffic regularly passes about 150 payments/s, or before a wider public push, an upgrade replaces erasure-coded block spreading with Aptos-style batches: each validator sends its own payments once to everyone, and proposals list batch IDs. That roughly triples throughput on the same home links, to about 1,000/s. The reviewed design is ready: batches written to disk before voting, every vote gated on local execution, deterministic admission limits, batch IDs that bind epoch, author, sequence, count and both indexed roots, and a bounded inline fallback. It gets its own spec and milestone; the proposal format carries a version number, so the switch is an upgrade, not a redesign.

**Execution and payment flow.** A validator finalizes a block only after it holds the complete block, has executed and validated it, and has stored it durably; nothing is built on or finalized before certification. The header commits the post-state root and the receipts root, so payment finality equals block finality. Wallets send payments to a public node, which forwards them to the next two leaders and re-forwards them to later leaders every \~2 s until each is included or expires, so no single leader can censor it. There is no mempool gossip.

**What happens when things go wrong**

| Situation | Result |
| --- | --- |
| A validator loses power or internet | The rest finalize while more than two-thirds of stake is online; it rejoins by fetching finalized blocks; it loses rewards only |
| Lost packets | TCP resends; each vote goes to every validator and only a quorum is needed; missing data is fetched from any holder |
| High ping or a slow validator | The chain moves at the speed of the fastest two-thirds of stake |
| Leader offline or misbehaving | Timeout (about 1 s under load, up to about 3 s when idle), the view is skipped, the next leader proposes |
| Power cut during a write | Atomic, checksummed commits; on restart a block is whole or absent |
| More than one-third of stake offline | The chain pauses without forking and resumes when enough return |

## Cryptography

Every key and signature carries an algorithm label, and the chain keeps a list of allowed labels. Launch uses only finalized NIST standards; better schemes arrive by upgrade, never by redesign.

| Use | Scheme | Rust implementation (pinned exact versions) |
| --- | --- | --- |
| Payments, votes, validator consensus key | ML-DSA-44 (FIPS 204) + Ed25519, both must verify | RustCrypto `ml-dsa` ≥ 0.1.2; Ed25519 with ZIP-215 rules (`ed25519-consensus`) |
| Recovery keys, validator authority key | SLH-DSA-SHA2-128s (FIPS 205), 7,856-byte signatures | RustCrypto `slh-dsa` |
| Validator links | X25519 + ML-KEM-768 inside Commonware's handshake | Commonware's `MlKem768` (aws-lc) and `X25519` (`x25519-dalek`) (decision 0023) |
| Hashing, addresses, roots | SHA-256 | RustCrypto `sha2` |

**Hybrid signature format.** Kestrel uses RFC 10073's standard MLDSA44-Ed25519-SHA512 composite exactly, rather than a custom variant: a fixed prefix, the suite label, a one-byte context length, the context, then a SHA-512 prehash of the message. The context encodes chain ID, protocol version and role (`tx`, `vote`, `handshake`) unambiguously. There is no separate proposer signature: a leader commits to its proposal only through its durable notarize vote (decision 0002). Both halves sign the same bytes, the label is also passed to ML-DSA, and both must verify. Weak and small-order Ed25519 keys are rejected at registration, and acceptance test vectors, including ZIP-215 edge cases, are published.

**Identity never depends on signature bytes.** Transaction IDs, vote de-duplication and block transaction roots hash the signed message, not the signature. ML-DSA encodings have had second valid forms, and once Ed25519 falls to a quantum computer the hybrid becomes malleable.

**One verifier, tested against others.** A chain splits if two validators disagree on whether a signature is valid. Kestrel pins RustCrypto `ml-dsa` 0.1.2 or later (0.1.2 adds constant-time fixes after CVE-2026-22705 and CVE-2026-24850) and runs differential tests against aws-lc-rs and libcrux with mutated and non-canonical signatures. aws-lc-rs 1.19 now derives keys from a seed and AWS-LC FIPS 4.0 was validated in November 2026, but its verification API takes no context string, which RFC 10073 needs, so it serves as the cross-check. None of the RustCrypto crates has an independent audit.

**Key derivation.** 256 bits of random entropy form a 24-word BIP-39 phrase; standard NFKD and PBKDF2-HMAC-SHA512 give a master seed. Versioned, hardened-only HKDF-SHA256 paths, keyed by network, account index, suite and purpose, give the 32-byte ML-DSA seed (FIPS 204's ξ), the Ed25519 seed and the SLH-DSA recovery key. Every account enrolls its recovery key automatically from the same phrase, which covers a quantum emergency; a second, separate phrase is optional protection against theft of the first. Validator authority keys always use their own phrase. Restore test vectors are published for both phrases. There is no post-quantum equivalent of BIP-32 public derivation, so watch-only wallets import public keys.

**Validator handshake.** Commonware's handshake (SAKE: signed ephemeral X25519, pluggable identity signer) is extended with ML-KEM-768, in the shape Commonware issue #5905 proposes. The key derivation binds both X25519 shares, the ML-KEM public key and ciphertext, both shared secrets, both identities, both roles and the suite, as NIST SP 800-227 advises. The spec covers key confirmation in each direction, rejection of all-zero X25519 results and of downgrades, and erasure of ephemeral secrets. The identity signer is the validator's ML-DSA-44 + Ed25519 key, and the exact combiner gets its own review. If Commonware merges its own post-quantum handshake first, Kestrel adopts it instead.

**Retiring Ed25519.** NIST IR 8547 (final, October 2026) deprecates Ed25519 after 2030 and disallows it after 2035. An `ML-DSA-44-only` label is reserved; an upgrade can activate it at a set height, after which accounts move with a change-key transaction.

**Mainnet crypto checkpoint.** At the end of the testnet year, ML-DSA-44 + Ed25519 is the default. Kestrel switches a role only when the replacement is final and independently reviewed: Falcon after FIPS 206 is final with a reviewed fixed-point implementation; signature compression after an audit and a published post-quantum security proof; any NIST Round 3 scheme after it is standardized.

## Addresses and the wallet

The CLI is the product: calm defaults, full power behind flags, and verification that runs silently and speaks only when something fails.

**Addresses.** An address is `k1`, a type character (wallet now, contract later), then the Bech32m encoding of a 32-byte hash: SHA-256 over a `KESTREL-ADDR` tag, the type, the suite, the canonical ML-DSA-44 and Ed25519 public keys, and the fingerprint of the account's SLH-DSA recovery key (crypto spec, Addresses). Because the recovery fingerprint is part of the address, every account is covered from the moment it exists, even one that only ever receives. That is 61 characters, all lowercase, with a 6-character checksum guaranteed to catch up to four wrong characters. The security target is explicit: finding keys for one chosen address costs about 2^128 quantum queries, and attacking all accounts at once costs about 2^128/√T for T accounts, about 2^113 even at a billion accounts. Contract addresses, when contracts arrive, use their own type.

```
k1q7 sl3g csrp cyle 0t66 x00q 0p0g z6u6 lt7h xgrh aed6 y3rq j7mz unqm rn7p 3
```

The example is the first account of the crypto spec's test phrase (`vectors/addresses.json`). The CLI always prints addresses in full, in groups of four; copying gives the address without spaces.

**Commands**

| Command | What it does |
| --- | --- |
| `kestrel wallet create` / `restore` | New wallet or restore from a 24-word phrase; offers to create the separate recovery phrase |
| `kestrel receive` | Shows the address and a QR code, copies it |
| `kestrel request <amount>` | A signed payment request (address, amount, optional reference, expiry) as a QR code or text |
| `kestrel send <amount> <address or request>` | Confirms the full address and fee, sends, waits for verified finality |
| `kestrel balance`, `history` | Verified balance and receipts |
| `kestrel stake`, `delegate`, `undelegate` | Staking from the wallet |
| `kestrel validator setup` | Guided validator setup (see Validators) |
| `kestrel node start` | Runs a public node that serves wallets |

Global flags: `--json` for scripts, `--verbose`, `--network`, `--node`, `--trust-node`. Every command has `kestrel help <command>` with examples. The CLI never says "quantum-safe"; the docs explain the cryptography.

**Self-verification (on by default).** The wallet makes three separate promises and shows which one fails. *Authenticity*: everything it shows is proven by finality certificates. *Freshness*: the latest finalized header it holds carries a certified time within about a minute of the local clock, otherwise the CLI marks the balance as stale. *History*: before reporting a payment as verified, the wallet saves a self-contained proof of it (the receipt, its Merkle branch and the header ancestry back to a checkpoint) and keeps it forever; validators retain receipt branches and header ancestry for the 7-day window, and optional archive nodes beyond it. A wallet restored from its phrase alone gets back its balance and the last 7 days of history, not older receipts.

Each release pins the genesis hash and a recent certified checkpoint. Each epoch ends with a unique terminal header, finalized by the old set, that commits the next epoch number, the ordered next keys, their effective weights and the activation boundary; the wallet accepts a new set only through that header. Catching up means fetching one terminal header and its certificate per missed epoch, skipping every block in between.

| What | Size at 20 validators (estimate) |
| --- | --- |
| Validator set kept on the device | \~28 KB |
| One finality certificate | \~35 KB |
| One balance or receipt proof | \~1–2 KB |
| Catching up one missed day | \~63 KB |

Trust in a checkpoint expires a margin before the 7-day unbonding period, measured from the checkpoint's certified time and shortened for evidence delay and clock error. Checkpoints are issued every three days, independently of releases, signed by a dedicated hash-based checkpoint key that the release key can revoke; public nodes serve the latest one automatically, and the wallet checks it against keys pinned in its own binary, so a friend back from a two-week trip just runs `kestrel balance`. The wallet remembers the highest checkpoint it has ever accepted and never goes backwards, and a backup key only takes over through a revocation signed by the release key. `kestrel checkpoint import` remains the fallback.

**Scam defenses (no chain changes).** Full addresses always, never truncated. Warnings when a pasted address resembles one in the wallet's history but is not it. Incoming zero-value and dust payments flagged and hidden by default. Payment requests checked against the receiving address's own signature, so payers rarely copy addresses at all.

**Key storage and resets.** Wallet keys are encrypted at rest with the operating system's key store (Windows Credential Manager, the Linux secret service) or a passphrase, in files only the user can read. The 24 words are shown once and never written to logs, history or crash reports. A wallet that sees a new chain ID after a testnet reset says so, refuses stale payment requests and starts a fresh history.

## Accounts and transactions

Accounts are simple balances with a nonce; every transaction is bound to one chain, one account incarnation and a short validity window, so nothing can be replayed.

**Account state.** Balance, nonce and the stored public keys with the recovery fingerprint. They travel once, in the account's first outgoing transaction (about 1.35 KB extra); the chain checks that they hash to the address, and from then on uses the keys in state, including for payment requests. The wallet also saves a non-secret recovery descriptor (the original public keys, suite and fingerprint), so an account that has only ever received can still be recovered with the recovery key alone. State is roughly 1.5 KB per active account.

**Transaction format.** Version byte, chain ID, type, sender, nonce, a recent block reference, maximum fee per byte, tip, payload, then the authorization: suite label and composite signature (about 2,484 bytes). The recent block reference works as on Solana: a payment names the hash of a recent finalized block and is valid only while that block's certified time is less than 10 minutes before the including block's, so a payment can never be dated into the future or outlive its window. Block times come from proposers: each must be later than its parent's, a validator's application verification, which gates its certification, leaves pending, never rejects, a block more than 1 s ahead of its own clock (decision 0050), and historical replay checks only parent ordering. Validators keep their clocks within 500 ms (the wizard checks NTP), and a voter whose clock jumps pauses the votes that depend on its clock for 60 s (decision 0033). A plain transfer is about 2.6 KB.

**Launch transaction types**

| Type | Notes |
| --- | --- |
| Transfer | Optional 8-byte payment reference |
| Delegate, undelegate, redelegate, withdraw | Staking from any account |
| Validator register, update, rotate consensus key | Commission changes follow the rules in Staking |
| Change keys | Signed by the current keys or by the recovery key; used for lost keys and for moving to a new signature scheme |
| Replace recovery key | Replaces the recovery key committed in the address; only the old recovery key can authorize it |

**Reserved, not built at launch:** shield, shielded transfer and unshield (privacy), aggregated authorization (signature compression), fee payer and native multisig. Each has a type number and length-prefixed fields so it can be added without a format change.

**Account lifecycle.** The first payment to a new address creates the account, and the sender pays a one-time creation fee with a fixed minimum in KSTL, about 10× a normal fee, which is burned. As on major chains, there is no hard cap on the number of accounts: state is priced rather than capped (Solana and Algorand lock a deposit, Ethereum charges gas, Kestrel burns a creation fee), and on the testnet the faucet's global daily limit bounds how many accounts anyone can afford to create. Over the long run fees, not a cap, bound growth; testnet resets reclaim space, and disk use is tracked against the sizing. Validators are sized for about a million accounts (about 1.5 GB of state) in the testnet year. An account is deleted only after its balance has been zero for a full day of certified chain time with no stake, pending withdrawals or unpaid rewards; by then every payment it ever signed has expired. Accounts whose spending keys or recovery key were ever changed are never deleted. Every testnet reset uses a fresh chain ID.

**Emergency path (mainnet checkpoint, not built for the testnet).** The hybrid already survives a break of either half alone. If both were ever at risk, an upgrade could freeze composite-authorized spending and accept only recovery-key (hash-based) transactions that move funds to new keys. Every address already commits to a recovery key, so no account, not even a receive-only one, would be stranded. The testnet only stores the fingerprints; the freeze rules get their own spec before mainnet.

## Staking and economics

Anyone holding 1 KSTL can delegate; 1,000 KSTL of self-stake runs a validator. Rules follow what Ethereum, Cosmos and Sui proved in production, scaled down to a small set.

| Rule | Value |
| --- | --- |
| Minimum delegation | 1 KSTL |
| Minimum validator self-stake | 1,000 KSTL |
| Validator seats | Top N by stake (N = launch count, raisable), 5% hysteresis before a seat changes hands |
| Epoch | Daily; delegation counts from the next epoch |
| Redelegation | No unbonding wait; takes effect next epoch |
| Unbonding | 7 days |
| Voting-power cap | Weights are frozen per epoch, with defined rounding and ties; the top f validators together must hold less than one-third (with n ≥ 3f+1), so any f seats can fail safely; the set is checked with integers (3 × the top f's weight < W), rounding and tie rules ship with test vectors, and if too few seats qualify the previous set stays; excess stake earns rewards but no extra voting power (Sui style) |
| Commission | 0–25%; a raise is at most +2 points, takes effect 7 days after announcement, at most one raise per 7 days; cuts are immediate |
| Double vote (a leader's conflicting proposals count as conflicting notarize votes) | About 1% slashed at once and removal at the next epoch boundary; a correlation penalty (3× the share of stake slashed within 7 days) arrives with mainnet; delegators share it; slashable conflicts are specified exactly, penalties use stake at the time of the offense, total penalties cap at 100%, and stake stays slashable through unbonding and redelegation until evidence windows close |
| Downtime | Lost rewards; long absence loses the seat at the epoch boundary; no slashing |
| Fees | A fixed fee per byte on the testnet, burned; transactions already carry a maximum fee, so an EIP-1559-style adjusting base fee can switch on by upgrade. A tip goes to the leader. A fixed per-signature verification charge is a separate fee component, so large proofs can be priced later |
| Account creation | One-time burned fee, about 10× a normal fee |
| Rewards | New issuance paid to stake plus tips; the rate is open |
| Upgrades | More than two-thirds of stake (the consensus quorum) approves on-chain; activation at a set height; approval is separate from being online at activation |

**Small-set rules.** The validator set and its weights stay frozen until the epoch handoff; a removed validator leaves at the boundary, so the quorum denominator never changes mid-epoch. Upgrades need the same more-than-two-thirds quorum as consensus, so with seven equal validators five approve and one absent friend cannot block an upgrade. The testnet launches with seven genuinely independent operators where possible, publishes who runs what and on which ISP or host, and asks operators to announce planned maintenance. The stake cap limits identities, not people, so independence is a social commitment, not a cryptographic one. Only one commission raise can be pending at a time.

**Genesis.** The owner allocates the initial KSTL to early testers and assigns the friends' testnet validator seats. The faucet gives a small amount per address per day with a global daily cap, so no tester can drain it or buy up the seats. Testnet coins have no value and resets are allowed, announced in advance. If KSTL is ever sold, US securities law may apply; the owner gets legal advice before any sale.

## Validators

A validator is one home PC running `kestrel validator setup`; the wizard does the networking, keys and sync, and refuses the setups that cause double-signing elsewhere.

**Hardware.** A home PC with 4+ cores, 8 GB RAM, 150 GB free on an SSD and a 50 Mbps upload, on Linux or on Windows through WSL2; the full table is under Performance and hardware requirements. At friend-scale traffic the real load is far lower; the launch limits are sized so that full load still fits.

**What `kestrel validator setup` does**

1. Checks the machine: disk flush latency and whether the drive honours flushes, upload speed, clock sync (within 500 ms), on Windows that the data folder is inside the WSL2 Linux filesystem (not under `/mnt/c`) and the host's sleep and automatic-restart settings, and whether other validators can reach it (about 30% of home connections need a forwarded port or a relay, per the largest NAT-traversal study).
2. Creates three keys with separate roles: a hot consensus key held by the signer, a hot fee key with a small balance, and a cold authority key from a separate mnemonic that never touches the validator PC.
3. Syncs from a verified snapshot: the state root is checked against a finality certificate reached through the handoff chain from the checkpoint pinned in the release.
4. Registers the validator and its stake, then shows a one-screen status.

**Signer safety.** Kestrel uses Commonware Simplex's own vote journal: a validator's votes are written durably before they leave the process, replayed on restart, and the voter resumes from the highest floor recorded there. Kestrel's signer spec lists the exact state kept at each signing boundary (every vote decision and its exact bytes, so a retry re-sends the same signature) and enforces Simplex's exclusions across views. An ordinary restart, including a whole-committee power loss, trusts that journal under two stated assumptions, the same ones production proof-of-stake chains make: one machine per key, and a disk that keeps what it reports as flushed. The setup wizard rejects drives that fail a flush test. **A consensus key is never restored from a backup**: any sign of a restored disk, a copied key or a damaged journal retires that key for good, and the validator registers a new one through its offline authority key, effective at the next epoch. Authority keys sign key rotations and nothing else, under their own signature context.

**Networking.** Validators connect directly to every other validator over the post-quantum handshake, which binds the chain ID, so nodes from different testnet resets never mix; on the consensus channel they accept only known validator keys. Public nodes use a separate, rate-limited ingress channel that only submits payments and fetches blocks, certificates and proofs; it never carries votes. Validator IP addresses are shared only within the validator set, and leaders rotate every view, so a flooded home connection costs one timeout, not a stalled chain. An optional relay for validators behind strict NAT comes later; at launch the wizard asks for a forwarded port. Under WSL2 the wizard requires mirrored networking, so peers' addresses reach the validator unchanged. It checks the clock at setup, and the node checks it again after the host sleeps and wakes, because the handshake rejects stale timestamps (decision 0023).

**Resource admission.** Fees only deter traffic that executes, and testnet KSTL is free, so every node also enforces hard limits written in one spec before networking code: bounded signature-verification work and per-peer queues; duplicate suppression of exact envelopes before any expensive check, with verified transaction IDs cached separately so an invalid copy can never block a valid one; fair scheduling across peers; rate limits on public-node RPC and proof serving; global budgets for pending blocks, state growth and peer repair traffic. A peer that exceeds them is slowed, then disconnected.

**Public nodes.** Wallets talk to public nodes, never to validators. The owner runs one or two at launch; anyone can run one with `kestrel node start`; a validator can opt in with a flag if it accepts the exposure. The wallet ships with several public nodes and fails over between them. Because the wallet verifies everything, a public node can go offline but cannot lie.

**Releases and upgrades.** Releases are reproducible `--locked` builds, confirmed by an independent second rebuild and signed with an offline release key that has a backup key and a published revocation procedure. On the testnet, operators install signed releases by hand after `kestrel` checks the signature and the hash approved on-chain; automatic installation comes later. Upgrade approval, the release version and the activation height are all recorded in finalized state, and an upgrade is tested for compatibility and migration before activation. Feature switches that affect consensus or execution are set only by finalized state, never locally, so every validator runs the same rules at the same height.

**Coordinated restart (specified in M4; until then a halted testnet is reset with a fresh genesis and fresh keys).** The chain halts whenever the available signing weight falls below the quorum, for example when retired keys cannot be replaced because the epoch handoff itself needs a quorum. A signature cannot prove which block was the last one finalized or that the old committee has stopped signing, so recovery does not pretend to continue the same chain. Following Cosmos's genesis-export upgrades, operators report the highest finality certificate each holds, the owner exports the state at the highest one into a new genesis with a fresh chain ID and the replacement validator keys, and publishes it as a signed release. Balances, stake and accounts carry over; a block finalized after the export point but known to no reporting operator would be lost, which is the documented cost. The fresh chain ID keeps any old-key signature from ever counting on the new chain. Wallets move over through the release-key-signed genesis and warn if they hold a later finality certificate than the export point. Same-chain recovery waits for its own formal spec. The drill runs on real home PCs before the public testnet.

## Storage

A validator keeps current state, an hour of signed blocks, a week of payments without signatures and the small records the wallet needs forever; at a sustained 300 payments/s that is about 30 GB of history, and at friend-scale traffic a few gigabytes.

| Data | Kept for | Size (estimate) |
| --- | --- | --- |
| Account state | While the account exists | \~1.5 KB per account |
| Certified blocks with signatures | Durable in marshal's cache before the finalize vote; a finalized block reaches the write-ahead log before state is published (decision 0034); kept 72,000 heights, at least 1 hour, for peers catching up | \~2.6 KB per payment; \~2.9 GB at a sustained 300/s |
| Finalized payments, signatures stripped | 7 days; older history only on optional archive nodes | \~150 bytes per payment; \~27 GB at a sustained 300/s |
| Finality certificates | 1 hour, except each epoch's terminal certificate and periodic checkpoints, kept forever with a compact header chain for proving old receipts | \~35 KB each at 20 validators |
| Epoch handoff records | Forever | \~63 KB per day at 20 validators, about 23 MB a year |
| Verified snapshot | The latest one, for new validators | About the size of state |
| Signer journal | Recent views | Kilobytes |

**State storage.** Commonware QMDB holds account state. Kestrel defines its own canonical state root, independent of QMDB's disk layout, because QMDB's v2026.11.0 re-encoding changed every root, genesis included. Spike S4 confirms that the pinned version supports state proofs at the newest finalized header, of an account's balance and of an account's absence, and historical receipt proofs through `history_root`. QMDB does not prove state against older roots, and the wallet does not need it: older payments are proved by receipts (storage spec Q6).

**Sync after pruning.** A new or wiped validator never replays signatures. It follows terminal epoch headers from the release-pinned checkpoint to a recent finalized header, downloads a snapshot of state, checks the snapshot against that header's state root, then fetches the finalized blocks after it, each checked against a finality certificate directly or through its certified descendants. The same path rebuilds a validator after disk loss.

**Disk wear.** At a sustained 300 payments/s with 20 validators, signed blocks write about 67 GB a day, slim payment bodies about 4 GB and finality certificates about 12 GB: about 83 GB a day, about 30 TB a year before amplification, which a 300 TB-rated consumer SSD absorbs for about a decade. At friend-scale traffic it is a rounding error; S1 measures real host writes. Original signatures are not kept after the first hour: certificates prove history, and optional archive nodes keep the signatures for anyone who wants to recheck them.

**Crash safety**

- Every stored record carries a checksum; corruption stops the node and is never treated as missing data.
- A block, its state changes and its receipts commit atomically. A certified block is durable in marshal's cache before its finalize vote is released, and reaches the write-ahead log before state is published (decision 0034).
- The signer journal is flushed before any vote signature is released.
- When the disk is nearly full, the node stops cleanly before anything is half-written.
- On restart, the node checks its stores against its storage boundary record, lets marshal deliver what it missed and rejoins. Target: voting again within about 10 seconds of restart with no data lost, measured in S5 by crashing at every flush point on Linux and on Windows under WSL2.

## Performance and hardware requirements

Sized for 20 validators on a 50 Mbps upload (the launch committee of 7 uses less), Kestrel carries about 300 payments/s with Commonware's stock block spreading, with blocks final in \~0.25 s and payments in \~0.4 s. The planned batch-spreading upgrade raises that to about 1,000/s on the same links. These are estimates from the sizes above; spike S1 measures total interface bytes, leader bursts and wallet-observed latency.

**Upload per validator** (n = 20, f = 6, 4 blocks/s, 75 payments of \~2.6 KB per block)

| Traffic | Upload |
| --- | --- |
| Its notarize and finalize votes to 19 peers (\~2.5 KB each) | \~3 Mbps |
| Forwarding its erasure-coded piece of every block (1/7 of a block to 19 peers; 20/7 ≈ 2.9× expansion overall) | \~17 Mbps |
| Serving blocks and certificates that peers are missing | \~1 Mbps |
| **Sustained total** | **\~21 Mbps** |
| Extra burst while leading: the coded block (\~560 KB) leaves in \~90 ms | \~50 Mbps for that moment |
| Idle: an empty block every \~2 s, votes only | \~0.4 Mbps, about 0.12 TB a month |

The block byte limit is set so a full coded block leaves a 50 Mbps leader in about 100 ms; that limit, not CPU or disk, caps launch throughput at about 300 payments/s.

**Latency** (North America plus Europe)

| Step | Time |
| --- | --- |
| Block finality: propose, notarize, finalize (three network delays to the fastest two-thirds of stake) | \~0.25 s p50 |
| Payment: wallet to public node to leader, the next block, finality, receipt proof back to the wallet | \~0.4 s |

**CPU.** About 300 payment and 160 vote checks per second, each an ML-DSA-44 plus Ed25519 composite. At a cautious 0.1 ms per check on an older x86 desktop, that is about 5% of one core.

**Disk.** Certified blocks with signatures are kept for an hour, then payments are kept without signatures, about 150 bytes each: about 3.9 GB a day and 27 GB for the 7-day window at a sustained 300/s. State, snapshots, receipts, indexes, the write-ahead log and compaction need room beside that. At friend-scale traffic the total is a few gigabytes.

**Hardware requirements**

| Component | Minimum | Recommended |
| --- | --- | --- |
| CPU | 4 cores, 2018 or newer | 6–8 cores |
| RAM | 8 GB | 16 GB |
| Disk | 150 GB free on an SSD; no hard drives | 500 GB NVMe |
| Upload | 50 Mbps | 100 Mbps or more (fiber) |
| Download | 100 Mbps | 300 Mbps or more |
| Monthly data | Under 1 TB at friend-scale traffic; about 7 TB each way at sustained full load | Unmetered |
| Operating system | Linux (Ubuntu 24.04 LTS), or Windows 11 22H2 or later with WSL2 (Ubuntu 24.04) in mirrored networking mode (decision 0023) | Same |
| Router | A forwarded port (the setup wizard checks); an optional relay comes later | A forwarded port |
| Power | None | A UPS is optional; an outage costs only rewards |

A rented server is allowed. OVHcloud's US VPS-2 is $8.50 a month for 4 vCores, 8 GB RAM, 75 GB NVMe and unmetered 1 Gbps ([OVHcloud](https://us.ovhcloud.com/vps/)); it meets everything except disk at sustained full load.

**Raising the limit later** (estimates; disk becomes the next limit)

| Upload floor | Stock spreading (payments/s) | With batch spreading (payments/s) |
| --- | --- | --- |
| 50 Mbps (launch) | \~300 | \~1,000 |
| 500 Mbps | \~3,000 | \~9,000 |
| 1 Gbps | \~6,000 | \~18,000 |

Each step is an upgrade vote on the byte limit or the batch-spreading milestone, not a redesign, but disk becomes the limit: a sustained 1,000 payments/s writes about 225 GB of signed payments a day and keeps about 91 GB for the 7-day window, so higher limits ship together with updated hardware requirements and retention rules.

## Security model

Kestrel is safe while more than two-thirds of stake is honest, and live while more than two-thirds of stake is honest and online; nothing in this design trades that for speed.

**Invariants (never weakened)**

1. The signer journal is flushed before any vote signature is released; signing floors only move forward.
2. A validator finalizes only a complete block it has executed, validated and stored durably; notarize votes follow Commonware's coded verification, and cached or partial data never substitutes for execution.
3. A certified block is durable in Commonware marshal's cache before its finalize vote is released, and reaches the write-ahead log before state publication or receipts (decision 0034).
4. Every quorum is more than two-thirds of stake; every threshold in the stake-weighting spec has a written safety argument.
5. Every signature binds chain ID, version, role and algorithm label; both halves of a hybrid must verify.
6. Validator links are always encrypted and authenticated with post-quantum key exchange.
7. Corruption stops the node; it is never turned into absence or success.

**Threats and defenses**

| Threat | Defense |
| --- | --- |
| Double-signing after a crash, restore or cloned key | Commonware's durable vote journal; one machine per key; a restored or copied key is retired; cross-view exclusions; coordinated restart if too little signing weight remains |
| A drive that lies about flushing | The setup wizard rejects drives that fail the flush test; a drive that silently loses flushed data is a documented residual risk |
| Two implementations disagree on a signature (chain split) | One pinned verifier per scheme; differential and canonical-encoding tests; IDs never hash signature bytes |
| A flaw in ML-DSA's math | Ed25519 half until 2030; recovery-key emergency path; scheme labels for a swap |
| A quantum computer | Every authorization has a post-quantum half; addresses are 32-byte hashes; handshakes use ML-KEM-768 |
| More than one-third of stake offline | The chain pauses without forking; the voting-power cap and diversity of hosts and ISPs make it unlikely |
| DDoS on a home leader | IPs shared only among validators; leaders rotate every view; optional relay; a flooded leader costs one timeout |
| A lying public node | The wallet verifies certificates and state proofs; a node can only withhold |
| Long-range fake history | Release-pinned checkpoint; a wallet offline longer than unbonding requires a fresh checkpoint |
| Address poisoning and lookalike addresses | Full addresses always; lookalike warnings; dust hidden; signed payment requests |
| Collusion in a small set (the Ronin pattern: 4 of 9 keys at one company) | Voting-power cap; published operator, host and ISP diversity; stake shares shown when delegating |
| A compromised dependency or build | Pinned `--locked` dependencies with cargo-audit, cargo-deny and cargo-vet; reproducible builds; on-chain approved release hashes |
| A panic in new code halts the chain | Execution rejects bad input deterministically; feature gates; drilled halt-and-restart path |
| After batch spreading arrives: a validator floods or poisons batches | Per-block byte quota per validator; deterministic admission limits identical on every validator; every included payment pays fees |

**O1 (cloned or rolled-back signing state can double-sign)** stays open until the signer spec and S5 show the rules above hold: Commonware's durable vote journal, one machine per key, retirement of any restored or copied key, rotation through the authority key, and, from M4, coordinated restart when too little signing weight remains. A silent whole-disk rollback on a drive that lies about flushes is a documented residual risk, as on every proof-of-stake chain. Tests cover restore from backup, two machines holding one key, a whole-committee power loss and simultaneous restart, and filesystem rollback, on Linux and on Windows under WSL2. An independent specialist reviews the signer, the consensus patches and the handshake before the public testnet.

**Open finding F1 (journal damage inside one section).** Commonware's journal detects a checksum failure in already-flushed signer journal data but cannot tell it from a crash's torn write, so it truncates the section instead of stopping. This is an explicit, time-boxed exception to invariant 7 (corruption stops the node). It must be closed by an upstream Commonware fix or Kestrel's own before M5 (decision 0004).

**Trust anchors.** Beyond the validators' stake, users trust exactly three owner-held keys: the release key (software and restart genesis), its backup key, and the checkpoint key (fresh checkpoints for long-offline wallets). They are hash-based, kept offline, signed under separate contexts and revocable by the release key. A wallet that stays online and follows epoch handoffs needs none of them after installation.

## Codebase

A fresh public Rust workspace that writes only what no proven crate provides; the earlier Kestrel prototypes, `kestrel-pos` and its successor, are reference material only and stay untouched.

| Crate | Owns | Reuses |
| --- | --- | --- |
| `kestrel-crypto` | Algorithm labels, hybrid signature format, addresses, key derivation, differential tests | RustCrypto `ml-dsa`, `slh-dsa`, `ml-kem`, `sha2`; `ed25519-consensus` |
| `kestrel-protocol` | Transaction, block header, certificate and handoff formats; canonical encodings | Commonware codec |
| `kestrel-consensus` | The Simplex patches and their specs; batch spreading later | Commonware Simplex, marshal, resolver, broadcast |
| `kestrel-execution` | Ledger, staking, fees, canonical state root | Commonware QMDB |
| `kestrel-signer` | Signer journal and its integrity checks, cross-view exclusions, key rotation; coordinated-restart support in M4 | Commonware storage primitives |
| `kestrel-node` | Validator and public-node runtime, sync, setup wizard | Commonware runtime, p2p (handshake extended), deterministic simulation |
| `kestrel-wallet` | Light-client verification, wallet keys, payment requests | `kestrel-protocol`, `kestrel-crypto` |
| `kestrel-cli` | The `kestrel` binary and its output style | `clap` |

Commonware is pinned at v2026.11.0. Kestrel's patches live in a small, documented fork and are offered upstream where useful. Estimated size: 20,000–30,000 lines of production Rust, reported at each milestone. CI runs `cargo fmt`, strict Clippy, the locked test suite, cargo-audit, cargo-deny and cargo-vet on every change.

## Build plan

Two specs come first, because each changes what gets signed or stored: signer restore, rotation and halt recovery; and how a wallet authenticates the next validator set and judges freshness. The stake-weighting spec is written inside S1. Five spikes then test the risky parts before the real build; each has a pass bar, and a failed bar changes the design before code depends on it.

| Spike | What it builds and tests | Pass bar |
| --- | --- | --- |
| S1 Consensus on home links | Stake-weighting spec with a small Quint model and twins tests; the post-quantum vote scheme; local certificates. 7 and 13 validators on real home PCs (Linux, and Windows under WSL2) across North America and Europe, with 5% packet loss, 100–200 ms jitter, kill -9 mid-block, exactly one-third of stake cut off and reconnected, skewed stake weights, epoch-boundary pruning, wallet restore, signer rollback, a flooded leader, and consensus votes prioritized over block traffic on a saturated home link | No safety violation in any run; p50 block finality at most 0.35 s and p99 at most 1 s in healthy runs, and wallet-observed payment p50 at most 0.5 s at 7 validators and 0.6 s at 13, with p95 and p99 reported; sustained upload at most 25 Mbps at 300 payments/s; the chain resumes after every fault |
| S2 Cryptography | Hybrid format and published test vectors, message-hash IDs, key derivation, canonical encodings, differential tests against aws-lc-rs and libcrux | Zero disagreements across millions of mutated signatures; every non-canonical encoding rejected |
| S3 Handshake | Commonware's handshake with X25519 + ML-KEM-768 and an ML-DSA-44 + Ed25519 identity | Transcript-binding and downgrade tests pass; switch to Commonware's version if it merges first |
| S4 Storage and wallet proofs | Canonical state root over QMDB; tip state proofs (balance and absence) and historical receipt proofs; handoff-chain verification from a pinned checkpoint; live consensus at 7 and 19 validators, 20-member byte targets from signed wallet fixtures | From a checkpoint up to 6 days old, the wallet proves a balance using under 1 MB and verifies a 6-day-old receipt after one-hour signature pruning |
| S5 Validator setup | Flush-latency and lying-drive tests, NAT detection, Commonware's vote journal, the one-machine-per-key check on Linux and on Windows under WSL2 | A crash injected at every flush point never produces a double vote; a whole-committee power loss, simultaneous restart, Windows host sleep and wake under WSL2, and filesystem rollback all end in a safe restart or a safe halt |

S5 is split around M1 (decision 0028): its flush-latency and power-loss checks run before M1; the rest of S5 runs once M1's devnet runs.

**Milestones** (each starts only with the owner's approval; safety-critical changes get an independent review)

1. M1 Local devnet: every component on one PC under Commonware's deterministic simulation.
2. M2 Friends testnet: a fixed validator set, a faucet, `send`, `receive` and `balance` with verification, one public node.
3. M3 Staking: delegation, daily epochs, commission rules, penalties and seat changes.
4. M4 Operations: feature gates, signed reproducible releases, the updater, a halt-and-restart drill.
5. M5 Public testnet, after an independent specialist review of the signer, consensus patches and handshake: anyone can join with `kestrel validator setup`; several public nodes; full docs.
6. M6 Batch spreading: when real traffic regularly passes about 150 payments/s, or before a wider public push; its own spec and review first.
7. M7 Mainnet crypto checkpoint, about a year after M5, with no fixed date.

## Development plan

Kestrel is built spec-first in small reviewed steps, with one short status page, one spec per subsystem and lean tests, so the owner and Claude always know what the code does and why. This answers what went wrong in Kestrel 1 and 2: evidence dumps and generated reports filled the repository, tests outgrew the code, long instruction files buried the rules, and sessions lost track of where things stood.

**Repository layout**

```
kestrel/
  CLAUDE.md         what Kestrel is, the rules, where things live, commands (under ~80 lines)
  docs/             plain Markdown; opens as an Obsidian vault
    STATUS.md       the one current-state page: milestone, done, next step, open issues
    spec/           one authoritative spec per subsystem: consensus, batches, crypto,
                    formats, execution, signer, wallet, network, storage
    decisions/      numbered decision records, one page each, superseded but never rewritten
    guides/         install, wallet, validator setup
  crates/           the eight crates under Codebase, each with a README of what it owns
                    and the invariants it keeps
  sim/              the one deterministic simulation suite
  fuzz/             fuzz targets for every wire format
```

**The loop for every milestone**

1. The owner approves the milestone goal.
2. Claude Code writes or updates the spec pages and a decision record, in plan mode, before any code.
3. Codex reviews the spec, and the owner approves it.
4. Claude Code builds it in small pull requests, one concern each, aiming for about 400 lines of hand-written logic. Adding a dependency such as a Commonware crate, generated files, lockfiles and pure moves or renames don't count; a bigger feature becomes a stack of small pull requests that each build and pass on their own.
5. CI runs the full suite on real Linux and Windows machines on every pull request (free on GitHub for a public repository) and must pass: `cargo fmt`, strict Clippy, the tests, cargo-audit, cargo-deny and cargo-vet.
6. Codex reviews each pull request against the spec; every finding is fixed or answered in the pull request.
7. The owner merges with a merge commit (no squash, no force-push) and tags the milestone.
8. Claude updates `STATUS.md` and reports the production line count.

**Session rules for Claude.** Start by reading `CLAUDE.md`, `STATUS.md` and the spec for the task. One task per session. End with `STATUS.md` updated and nothing half-done left uncommitted. Code that disagrees with its spec is a bug in one of them and is fixed before moving on.

**Testing (lean)**

| Area | How it is tested |
| --- | --- |
| Signer, consensus patches, batch spreading, crypto formats, storage crash recovery, execution determinism | Thoroughly: unit tests, fault injection, the simulation suite, and a failing test before every bug fix |
| Wire formats | Fuzzing and published test vectors |
| The whole system | One deterministic simulation suite and one local-devnet script |
| Everything else (CLI, setup wizard, tooling) | A test only when a bug is found |

Every safety invariant has at least one reproducible case: a test vector, a model-checker case or a regression test. Tests live next to the code they test, and there are no home-made test frameworks. Benchmark results go in a small table in the pull request; raw logs stay out of git.

**Running tests without waste.** While working, Claude runs only the tests of the crates it changed (`cargo nextest run -p <crate>`), plus the simulation suite when consensus, batches, the signer or storage changed. The full suite runs once in CI per pull request, never repeatedly by hand. Fuzzing and long simulation runs happen nightly in CI, not in Claude sessions.

**Knowing what changed.** Every pull request uses one template: what changed and why, the spec section it implements, the tests run and their result, risks, and anything left undone. Codex reviews only the diff plus the spec pages it touches, which keeps reviews sharp and cheap. Each crate's public interface is listed in its README, so a reviewer can tell when a change crosses a boundary.

**Claude Code skills.** Use a small set: writing-plans for each milestone plan, test-driven-development for safety-critical code and every bug fix, systematic-debugging when something fails, verification-before-completion before claiming anything works, requesting-code-review and receiving-code-review for the Codex loop, and finishing-a-development-branch to wrap up. Skip parallel subagents and subagent-driven development by default; they cost much more usage for little gain at this size.

**Usage budget.** One milestone task per session; plans and specs are written once and referenced, not re-read in full; Claude reads the files a task touches, not the whole repository; and Codex reviews diffs, not the codebase.

**Code rules.** Files stay under about 500 lines. No trait or abstraction until there are two real implementations. No configuration option without a user who needs it. Feature gates only for protocol features. Each crate's README lists its invariants and changes with the code.

**Obsidian.** `docs/` is plain Markdown with relative links, so it opens as an Obsidian vault for planning and reading; nothing depends on Obsidian.

## Testnet-year watch list

The testnet year exists to watch these; each row says what would change Kestrel if it lands.

| Item | Status, December 2026 | Expected | What it would change |
| --- | --- | --- | --- |
| FIPS 206 (Falcon / FN-DSA) | No public draft; NIST plans fixed-point key generation and signing | Draft 2027; final late 2027 to 2028 | Falcon becomes a candidate for votes and payments (666-byte signatures against ML-DSA-44's 2,420) |
| NIST additional signatures, Round 3 | Eight candidates incl. SQIsign, MAYO, UOV, FAEST; HAWK withdrawn July 2026 after a key-recovery attack | NIST conference late spring 2027; about two years of review | A much smaller standardized scheme could later replace ML-DSA |
| SP 800-230 (limited-use SLH-DSA) | Draft April 2026; six smaller parameter sets, at most 2^24 signatures per key | Final date unknown | Smaller recovery-key signatures |
| Signature aggregation | Aerie (Falcon, research preprint), Ethereum leanSig/leanMultisig, BNB pqSTARK | Ethereum targets post-quantum security by end of 2027 | Compressed payments or votes through the reserved slot |
| Commonware post-quantum work | Unmerged pull requests and issues (#5183, #5187, #5905, #6022); no new release since v2026.11.0 | Unknown | Adopt upstream schemes and handshake instead of Kestrel's patches |
| Lattice cryptanalysis | Late-November 2026 quantum-lattice papers judged no threat to standardized parameters by the UK NCSC | Ongoing | A real break triggers the recovery-key emergency path |
| aws-lc-rs | Version 1.19 derives ML-DSA keys from a seed and AWS-LC FIPS 4.0 was validated in November 2026, but its verify API takes no context string | 2027 | A FIPS-validated cross-check, possibly the primary library |
| Hardware wallets | Ledger experimental ML-DSA (June 2026), hardened version planned for 2027 | 2027 | Hardware signing for wallets |
| Carnot 2 (Commonware) | A 3f+1 Simplex-based design with about 1.5× worst-case data expansion; not implemented | Unknown | Lower upload per payment |
| Certificate-free post-quantum BFT (Anza DQS, Category Labs Quantum Cadence) | 2026 papers that build quorums locally from individual votes | Research | Confirms or refines Patch 3 |

## Risks and open questions

The biggest risk is the Commonware patches, because they touch consensus; everything else is a parameter or a swappable component.

| Risk | Likelihood | Impact | Mitigation |
| --- | --- | --- | --- |
| A stake-weighting bug, especially in the coding threshold | Medium | Safety | Written spec and Quint model before code; twins tests; independent review |
| Local certificate assembly misses a path and stalls liveness | Medium | Liveness | S1 fault runs; resolver fetch on every missing certificate |
| Home links miss the latency or upload targets | Medium | Experience | S1 measures first; lower the block limit or slow the block time |
| A young ML-DSA crate has another verifier bug | Medium | Chain split | One pinned verifier; differential tests; fast patch release |
| WSL2's virtual disk weakens flushes on Windows hosts | Medium | Double-sign | S5 tests; the setup wizard refuses drives that fail the flush test |
| Few validators, concentrated stake | High early | Liveness, collusion | Voting-power cap; diversity published; the owner seeds independent operators |
| Commonware upstream diverges from the fork | Medium | Maintenance | Small documented patches; offer them upstream; rebase per release |
| QMDB format changes again | Low | Rebuild | Canonical state root independent of the database layout |
| After batch spreading arrives: a proposal references a batch some validators lack, so views time out | Medium | Liveness | Leaders propose only batches they have held briefly; voters fetch missing batches before voting; S1 fault runs |

**Open questions for the owner**

1. Total KSTL supply and the staking reward rate.
2. The fee floor and the account-creation fee in KSTL.
3. Launch committee and the state budget the sustained-load test must pass (proposed: 7 validators and 1 million accounts, about 1.5 GB of state).
4. Whether accounts can set a "reference required" flag (stops lost deposits to exchanges; proven on Solana and Stellar; a format change, so decided before launch).
5. Whether fee payer and native multisig ship in M3 or wait for mainnet.
6. Decided (owner, 2026-12-11): daily epochs (delegation changes take up to a day; wallet records stay small). Because block intervals vary, the M3 staking spec keeps each epoch at about one day (STATUS).

## Sources

Size and bandwidth figures are estimates derived from the sizes cited here; spike S1 replaces them with measurements.

- Commonware: [RELEASE\_NOTES v2026.11.0](https://github.com/commonwarexyz/monorepo/blob/main/RELEASE_NOTES.md), [simplex schemes](https://github.com/commonwarexyz/monorepo/tree/main/consensus/src/simplex/scheme), [certificate.rs](https://github.com/commonwarexyz/monorepo/blob/main/cryptography/src/certificate.rs), [faults.rs](https://github.com/commonwarexyz/monorepo/blob/main/utils/src/faults.rs), [marshal/coding/types.rs](https://github.com/commonwarexyz/monorepo/blob/main/consensus/src/marshal/coding/types.rs), [SAKE handshake](https://github.com/commonwarexyz/monorepo/blob/main/cryptography/src/handshake/sake/mod.rs), [issue #5905](https://github.com/commonwarexyz/monorepo/issues/5905), [PR #5183](https://github.com/commonwarexyz/monorepo/pull/5183), [Return of the MAC](https://github.com/commonwarexyz/monorepo/blob/main/docs/blogs/mac.md), [Carnot bound](https://github.com/commonwarexyz/monorepo/blob/main/docs/blogs/carnot-bound.md), [Minimmit Quint model](https://github.com/commonwarexyz/monorepo/tree/main/pipeline/minimmit/quint)
- Weighted Simplex: [TON Simplex whitepaper](https://docs.ton.org/foundations/whitepapers/simplex)
- Standards: [RFC 10073 / composite ML-DSA](https://datatracker.ietf.org/doc/draft-ietf-lamps-pq-composite-sigs/), [NIST IR 8547 final](https://postquantum.com/security-pqc/nist-ir-8547-final/), [NIST Round 3 signatures](https://www.nist.gov/news-events/news/2026/05/nine-candidates-advance-third-round-additional-digital-signatures-pqc), [SP 800-230 draft](https://csrc.nist.gov/News/2026/nist-releases-draft-sp-800-230), [FIPS 206 status (pqc-forum)](https://groups.google.com/a/list.nist.gov/g/pqc-forum/c/1HXzjlMUU6Y/m/KNSPqC02BgAJ), [HAWK withdrawal (pqc-forum)](https://groups.google.com/a/list.nist.gov/g/pqc-forum/c/2r2u6SbHun4/m/JXBDCsVLBAAJ)
- Rust libraries: [CVE-2026-22705](https://github.com/advisories/GHSA-hcp2-x6j4-29j7), [CVE-2026-24850](https://github.com/RustCrypto/signatures/security/advisories/GHSA-5x2r-hc65-25f9), [libcrux verifier bugs](https://symbolic.software/blog/2026-02-17-ce-labs-mldsa/), [aws-lc-rs #964](https://github.com/aws/aws-lc-rs/issues/964), [Project Eleven on hardware wallets](https://www.projecteleven.com/blog/hardware-wallets-the-post-quantum-upgrade-problem)
- Other chains: [Solana quantum readiness](https://solana.com/news/quantum-readiness), [Algorand post-quantum roadmap](https://algorand.co/blog/algorand-post-quantum-cryptography-roadmap), [Ethereum quantum resistance](https://ethereum.org/content/roadmap/security/quantum-resistance/index.md), [Zcash quantum upgrades (CoinDesk)](https://www.coindesk.com/tech/2026/12/03/zcash-developers-line-up-quantum-resistant-upgrades-as-nsa-urges-faster-shift), [Tempo mainnet (The Block)](https://www.theblock.co/news/ecosystems/2026-03-18-tempo-mainnet-goes-live-with-machine-payments-protocol-for-agents-394131)
- Operations and incidents: [EIP-3076](https://eips.ethereum.org/EIPS/eip-3076), [EIP-155](https://eips.ethereum.org/EIPS/eip-155), [Cosmos ADR 041](https://docs.cosmos.network/main/build/architecture/adr-041-in-place-store-migrations), [Ronin post-mortem](https://roninchain.com/blog/posts/back-to-building-ronin-security-breach-6513cc78a5edc1001b03c364), [Solana outage history (Helius)](https://www.helius.dev/blog/solana-outages-complete-history), [Sui mainnet halts (The Block)](https://www.theblock.co/post/403124/sui-traces-three-mainnet-halts-to-upgrade-bugs-including-a-fix-it-knew-carried-halt-risk), [NAT traversal study](https://arxiv.org/html/2510.27500v1), [address poisoning (CMU CyLab)](https://cylab.cmu.edu/news/2026/01/07-blockchain-address-poisoning.html), [Stellar memo-less payments](https://stellar.org/blog/developers/fixing-memo-less-payments)
- Post-quantum BFT research: [Anza DQS](https://arxiv.org/pdf/2607.17700), [Quantum Cadence](https://arxiv.org/pdf/2610.32803), [Aerie (ePrint 2026/2501)](https://eprint.iacr.org/2026/2501)
