# 0054: M1 PR 9 takes the wallet CLI, and the devnet runs before S3

Date: 2026-12-15
Status: accepted (owner, 2026-12-15): the scope change, then the PR 9 plan (`docs/superpowers/plans/2026-12-15-m1-pr9-wallet-cli-and-devnet.md`, #106) with its D-1 to D-8 and two conditions (below).

## Context
Decision 0033 planned M1's PR 9 as the devnet alone (`kestrel devnet init`, `kestrel node start`, the load client and `scripts/devnet.sh`), built only after S3's handshake lands. That needs a Commonware release containing #6030 and #6031. Those PRs merged on 2026-12-09, but no release contains them yet (the latest is still v2026.11.0). The wallet commands were M2's.

The owner changed the scope on 2026-12-15, after PR 8:
- **PR 9 adds the wallet CLI, pulled forward from M2.** It is for the local devnet only, which can be wiped.
- **PR 9 has three parts:**
  - **9a:** signer provisioning before genesis.
  - **9b:** `kestrel devnet init`, `kestrel node start` and `scripts/devnet.sh` (network D1–D4) on Commonware's current transport. S3 stays parked until Commonware releases #6030 and #6031; it is then swapped in, and the devnet's keys are regenerated.
  - **9c:** the wallet CLI as in the design's CLI section:
    - `wallet create` / `restore`, `receive`, `send`, `balance`, `history`;
    - the global flags `--json`, `--verbose`, `--node` and `--trust-node`;
    - `kestrel help <command>` with examples;
    - addresses always printed in full, in groups of four;
    - calm output, and verification that is silent unless it fails (wallet-trust spec).
- **Out of scope:** stake and delegate (M3), checkpoints (F2), and validator setup (M5).
- **Principles:** Commonware first, delete before add, and a lean spec.
- **PR 10's measurement** moves to after 9b, on the real devnet.

## Decision
- **9a is specified first.** The owner's preferred direction (decision 0051, Consequences) becomes a signer spec change, brought for the owner's approval before any 9a code:
  - provisioning generates the key inside the record as unbound and exports only the public key;
  - one later write binds the chain ID;
  - there is no signing while the key is unbound;
  - there is no import API.
- **9b runs the devnet on Commonware v2026.11.0's transport.** That is SAKE with the validator's composite identity, X25519 key exchange and ChaCha20-Poly1305. The hybrid ML-KEM key exchange (S3) comes with the Commonware release. That is a dated exception to the hard rule "Transport" for the loopback devnet only. It replaces network D4's wait and O-N1's (a) for the devnet. The plan's D-2 states the exception exactly, and the root `CLAUDE.md` changes only with the owner's approval.
- **When S3 lands**, the devnet is wiped and its keys are regenerated. No devnet key or wallet file outlives the swap.
- **9c builds the wallet-trust spec's M2 wallet rules** that the commands need, against the devnet's single epoch.
- **PR 10** (characterization) runs after 9b, on the real devnet, and does not wait for 9c.
- **Decision 0033's PR list** is amended here and not rewritten. Item 9 is this decision's PR 9; item 10 follows 9b.

### Owner approval of the plan (2026-12-15, on #106)
- **Approved as written** (the owner's items 1, 2, 5, 6 and 7):
  - D-1, signer provisioning;
  - D-2, the transport, with D-3's devnet files;
  - D-6, the new dependencies;
  - D-7, what 9c leaves out;
  - D-8, the PR split.
- **The `CLAUDE.md` exception is approved:** classical X25519 on loopback devnets only, ending when S3 lands.
- **D-4 is approved with a guard** (item 3):
  - the path that trusts this machine's devnet exists only in builds with the CLI's `devnet` cargo feature;
  - CI's `release_has_no_devnet` fails if a release build of the CLI resolves that feature. It is the same check as `release_has_no_test_utils`, applied per package;
  - every wallet output in devnet mode is labelled `DEVNET`, `--json` included.
- **D-5's key derivation is approved with a floor** (item 4): PBKDF2-HMAC-SHA512 with at least 210,000 iterations (OWASP). The count is a named constant, `PASSPHRASE_ITERATIONS`, and the test `passphrase_iterations_pinned` pins it.

### Owner approval of 9a's signer spec (2026-12-15, on #107)
- **K7 and K8 are approved for M1,** where `kestrel devnet init` provisions and binds in one process.
- **Open, needed by M2 (friends testnet):** validators provision on their own machines, publish their public keys, and bind in a new process after genesis is built.
  - The spec forbids binding a reopened unbound record (K8; AR3's third case), so that flow does not work yet.
  - It is to be designed with O1 (rollback and clone protection) before M2, and is not patched now.
  - Decision 0051's "the same flow serves the devnet and, at M5, real validators" no longer holds: this decision supersedes it.
- **Build order (owner):**
  - all of PR 9 is built in order (9a, 9b-1, 9b-2, 9c-1, 9c-2, 9c-3), each as its own stacked PR with its Codex budget, without waiting for merges;
  - the work stops only for a decision that needs the owner, a High under process rule 3, or the end of 9c-3.

### 9a rulings while building (2026-12-15), for the owner's review
- **The sim's queued draw stays,** narrowed to make K7 draw each member's seed key.
  - Plan D-1 said to delete it. But the sim's committee keys come from fixed seeds, and its scenarios sign with them: `Validators::scheme(i)` forges certificates, and the twins harness signs votes. Deleting the queue means rebuilding every scenario's committee from provisioned records.
  - The sim now runs init's exact sequence (`provision`, the genesis, `bind`). The queue is a test-only seam in the sim's storage namespace. No signer function takes a secret.
  - The cost, if the owner wants it gone: that rebuild, as its own PR.
- **P1's sim case for K6 is deleted.** It powered off a member during "provisioning's new key", which was K6 until 9a. Provisioning is now K7 and K8, which the approved spec keeps out of P1 because an interrupted provisioning is discarded. K6 (`rotate-key`) has no M1 caller. The crash cuts of K6, K7 and K8 are the signer's unit tests.

### Owner decisions after 9b-1's process-rule-3 stop (2026-12-15)
- **Option A: no `--sync` in M1's `kestrel node start`.** A node whose stores are lost stops (network D2). D2 has one path: the stores and their chain check, then K1, then the networks, then the engine.
- **Real-network sync moves to M2.** It is designed together with bind-after-restart and O1, since both are a validator joining from its own machine. `Begin::Sync` and PR 8's sim coverage stay. This supersedes decision 0053 D-5's "PR 9's `--sync`".
- **The spec budget is used.** Round 2's Medium and both Lows are fixed in the same pass, with no further spec round; Codex reviews 9b-1's code as planned.
- **The 9a rulings are accepted.** K6 (`rotate-key`) has no M1 caller left, and M3's rotation (with its authorization, K6 step 4, and R1–R4's pending key) will not reuse K6's write unchanged, so its code is deleted rather than kept unused. The rule stays in the signer spec, marked not built.

### Owner decision after 9b-1's second process-rule-3 stop (2026-12-15)
- **Option A: `kestrel-cli` joins the Windows CI job's Linux-only list,** beside node, signer and wallet, and its `cfg(unix)` gate is deleted. The CLI runs the node and the wallet on Commonware's runtime, whose storage does not build on Windows (decision 0008). So on Windows the CLI runs under WSL2, as decision 0019 says for the wallet.
- A native Windows wallet would come later, from a crate free of Commonware's runtime. It is not built now.

### Owner rulings after the process-rule-3 stops on #110 and 9c-1 (2026-12-15)
- **#110, devnet init (marker file):** init creates the devnet directory itself, with one exclusive, owner-only `mkdir`, writes `init-unfinished` first and removes it last. `node start` refuses a directory holding the marker, and an interrupted init is removed by hand. The staging names, the stale-staging cleanup, the rename and `config::STAGING` are deleted, and network D2's wording follows. Fixed test-first, then a narrow Codex check of this change only.
- **9c-1, genesis-only trust:**
  - the wallet trusts only the genesis file, read once per command, and its chain ID is derived from it;
  - the node list and the client key only choose whom to ask, and nodes are never trusted;
  - the wallet also refuses a devnet holding the `init-unfinished` marker.
- **9c-1, the rest of spec round 2:** its three Mediums and its Low are fixed as proposed (`prompts/reviews/m1-pr9c1-codex-findings.md`). No third spec round runs; Codex reviews the code in 9c as planned.
- **X1a–X1d are approved** with these changes. 9c-1 to 9c-3 are built straight through, stopping only for a decision, a process-rule-3 High or the end, with the demo script at the end.

### Owner ruling after 9c-1's process-rule-3 stop in code round 2 (2026-12-15)
- **Wallet objects move to a CW journal** (partition `wallet-objects`), beside the `wallet-trust` Metadata. The Metadata sync stays the single commit point, and open uses `init_at_most(count)`. W1–W3 change accordingly; the objects directory, its file and directory syncs, the rename and the stray-file cleanup are deleted.
- **Round 2's five Mediums are approved as proposed:** `commit` consumes the store; only keys 2 and 3 are accepted; the stored anchor is re-checked through `Anchor::accept` from the genesis anchor; `verify_finalization` checks the committee's `max_encode_size` before decoding; `Pins` checks the empty history root.
- **Commonware's crash behaviour, confirmed before building** (pinned `commonware-storage` and `commonware-runtime` v2026.11.0):
  - `journal/contiguous/variable.rs:2365-2380`: `init_at_most` durably removes the suffix above the cap before it returns. `:1467-1478`: `publish` truncates the offsets and lowers the watermark before it deletes any data, so a cap below the synced size is supported.
  - `:2300-2311` and `:2318-2340`: the data blobs are the source of truth; torn trailing frames are repaired; retained data ending below the recovery watermark is corruption, never a silent loss. `:2510-2514`: `sync` persists the data and offsets journals.
  - `:2342-2343`: an error or a dropped future destroys the journal's handle.
  - `runtime/src/storage/tokio/mod.rs:215-256`: opening a blob creates its partition directory and syncs the partition and the storage root before the blob's header is written; an inherited partition is synced on first access.
  - `runtime/src/tokio/runtime.rs:433-441` with `storage/mod.rs:55-68`: at startup, on Linux, the runtime flushes the storage directory's whole filesystem (`syncfs`). The CLI therefore creates the storage directory before starting the runtime, and the CLI is Linux-only (above).
- **Standing rule for the rest of PR 9 (owner):** a process-rule-3 stop whose simpler design uses Commonware, deletes code, and touches only the wallet, the CLI or the devnet (not consensus, signing, the signer record, node storage or any wire format) is applied, recorded here and in the findings file as "applied under the owner's standing rule", and the work continues. Anything else, or a simpler design that is not clear, still stops.

### Owner rulings on 9c-3 (2026-12-16)
- **Amounts:** each is shown with the fewest decimals it needs, at least two, aligned on the decimal point (`Amount  5.00 KSTL` over `Fee     0.002762 KSTL`). There is no shared decimal count.
- **The address is stored in clear:** W4's `wallet-keys` partition holds the address hash as key 2, beside the sealed record and committed by the same syncs. `receive`, `balance` and `history` ask no passphrase; only `send` does. Opening the keys checks that they derive that address.
- **P3's re-check in `history`, "if small": not built in M1.** It needs a new wallet object kind (a pending send), a networked `history`, and a block-by-block receipt search with no bound, since nodes keep no account index. RT0's index (M2) makes it one query, so it moves to M2 with incoming payments. Until then P3's line says `Check kestrel balance before sending again.`
- **Incoming payments in `history`: M2,** with RT0's account index and its new query kind (a wire-format change).
- **`devnet init` prints the command** that copies `~/.kestrel/devnet` to a second `HOME`.
- **`--trust-node` and `--verbose` are not in M1,** and not in the help.

### Owner decisions on the wallet's look and passphrase (2026-12-16, 9c-4)
- **The passphrase is optional.** A devnet build never asks: its wallet's seeds are stored without a passphrase in the owner-only wallet directory. A release build asks; Enter on an empty one shows "No passphrase: anyone with access to this computer can spend from this wallet." and asks `Continue? [y/n]`. y stores them without one (W4 version 0x02); n asks again. `send` asks for a passphrase only when one was set.
- **An empty or mismatched passphrase asks again;** the create is never discarded. Any answer but y or n asks again too. The end of a script's answers stops the command with nothing saved.
- **The three-word check:** a devnet build skips it. A release build keeps it, after "Skip check? Only if you've stored the words safely [y/n]".
- **24 words only.** `Phrase::parse` already refuses any other count (crypto K1), so nothing changes.
- **The CLI's look** applies to every command (`crates/cli/README.md`, output style):
  - a dim header `Kestrel · DEVNET` (`Kestrel` in a release build), then a blank line;
  - dim section rules `── Title ───`;
  - a two-space margin and one blank line between blocks, wrapped at the terminal's width (at most 60 columns);
  - `›` prompts; `✓` green, `!` yellow and `✗` red marks, each error followed by one line of what to do; secondary text dim;
  - the 24 words in a numbered four-column grid;
  - addresses in groups of four, on two aligned lines (four on a narrow terminal);
  - label columns aligned, amounts aligned on the decimal point.

  Colour is used only on a terminal, and never with `NO_COLOR`. `--json` is unchanged. X1e's label becomes the header line; with `--json` it stays `DEVNET`.
- **Applied under the owner's standing rule (Codex 9c-4 round 1, its High):** a wallet with no passphrase is not stored as plain seed bytes. Such a record lived in a plain `Vec` in Kestrel's code and in CW `Metadata`'s map, against crypto Z1. CW's `Secret<T>` has no codec, so a zeroizing value would be a new mechanism. Version 0x02 instead seals the same record under the empty passphrase with one PBKDF2 iteration. This deletes the plaintext path, keeps one record layout and one decoder, and leaves no seed byte outside a zeroizing buffer. It gives no secrecy beyond the owner-only directory, which is what the owner chose. **For the owner:** confirm this reading of "stored unencrypted".

### Owner direction after PR 9 (2026-12-16): M1's finish and M2's core
- **Plan:** `docs/superpowers/plans/2026-12-16-m1-finish-and-m2-core.md`: M1 PR 10 (the loopback test, `send`'s speed, install, macOS, CLI polish round 2) and M2 PR 1 (validators on the owner's PC and MacBook over the internet). Built straight through, stacked, stopping only for a decision, a process-rule-3 High or the end.
- **Classical key exchange on any devnet address (owner).** Devnet builds (the CLI's `devnet` feature) may use B1's classical X25519 key exchange on any address, test keys only, until S3 lands. Authentication stays composite (post-quantum, I1–I3). A release build refuses any non-loopback devnet address. This widens the loopback exception above; the root `CLAUDE.md` exception changes with it.
- **New dependencies approved (owner) if small and widely used,** after `cargo vet` and `cargo deny`: a prompt library (`inquire` or `dialoguer`), `indicatif`, `comfy-table`, and small published crates for PCP/NAT-PMP and UPnP-IGD port mapping.
- **Moving a validator (owner):** `kestrel devnet export <i> <file>` and `import <file>`, owner-only, the signer record included, never in git; the same for a wallet's client key and devnet selector. The plan's P-8 builds it as a move (the source's copy is removed), under the signer rule that a copied key is never reused.
- **After this plan (owner):** a relay for carrier-grade NAT, token creation and staking.

### Commonware references for the interim transport (pinned v2026.11.0, `2a4fd93`)
- `p2p/src/authenticated/lookup/config.rs:27-35`: `Config { handshake: U, namespace }`.
- `lookup/network.rs:217`: `union(namespace, STREAM_SUFFIX)`.
- `stream/src/sake/protocol.rs:59-72`: `Sake { signer, synchrony_bound, max_handshake_age, version }`.
- `stream/src/cups/protocol.rs:119-127`: `Cups<H, C>`.
- `cryptography/src/handshake/sake/protocol.rs:281,321,381,395`: SAKE signs and verifies the transcript summary with an empty namespace (`transcript.rs:473-494`).
- `cryptography/src/lib.rs:115-144`: `Signer: Random`, with `from_seed` documented as for examples and tests only. CW calls `random` and `from_seed` only in tests, examples and benchmarks.

## Alternatives considered
- **Wait for the Commonware release before any devnet:** no date exists, and the wallet then has nothing real to talk to.
- **A classical-identity devnet** (Commonware's Ed25519 identity): this breaks the signature hard rule as well as the transport one. The composite identity costs only the handshake spec's I1–I3, which do not depend on #6030.
- **A wallet only for the simulation:** it would not exercise files, a real terminal, real processes or a restart.

## Consequences
- M1 now ends with a usable wallet on the local devnet. M2 adds the faucet, a public node and admitting arbitrary wallets (decision 0052).
- **Spec changes, each for the owner's approval in its own PR:**
  - signer (9a);
  - network D1 and D4, and handshake I1–I3 brought into force (9b);
  - wallet-trust X1 for the devnet's chain (9c).
- **Until S3 lands,** devnet traffic between processes on one PC has classical confidentiality only. Its identities are still composite-signed.

## Owner rulings after M2's stops (2026-12-16, evening)

- **Port mapping, option A** (M2-1b, process-rule-3 stop on UPnP lease ownership). Kestrel keeps PCP, then NAT-PMP, then UPnP. UPnP never touches a forward Kestrel did not create: it reads the router's table first, uses (never renews or removes) a forward to this computer that someone else made, and fails on one to another device. `kestrel node check` maps nothing: it reports the router's public address and the peer connections. Network D5.
- **P-8, option (a): a dated devnet exception for moving a validator.** Devnet builds only, test keys only, until bind after restart lands (M2's O1 design). `kestrel devnet export <i> <file>` moves a validator that has never started, once: a `moved` marker that `node start` refuses, then an owner-only archive, then the source removed. The open gap is one archive imported twice. The root `CLAUDE.md` carries the exception beside the transport's. Network D6.
- **DNS host names: IPv4 only for now** (M2-1a, process-rule-3 stop on Commonware's unbounded resolver). Revisit with a bounded resolver (a small CW patch). Network D1.
