# M1 PR 9: signer provisioning, the devnet and the wallet CLI, Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:executing-plans to implement this plan task by task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** real node processes on loopback form a devnet from one script, and a person runs the wallet commands against it: `kestrel wallet create`, `receive`, `send`, `balance` and `history`, each verified.

**Status:** approved (owner, 2026-12-15, on #106), with D-4's guard and D-5's floor (decision 0054). Each spec change still goes to the owner before its code: 9a's first.

**Spec:**
- `docs/spec/signer.md` (K1, K6, the signer record);
- `docs/spec/network.md` (PS2, D1–D4);
- `docs/spec/handshake.md` (I1–I3);
- `docs/spec/wallet-trust.md` (the M2 wallet rules, X1);
- `docs/spec/crypto.md` (K1–K3 and A1–A2);
- the design's "Addresses and the wallet" section.

**What exists:**
- **The node** (`kestrel-node`) runs every M1 component under CW's runtime: start, engine, clients, sync and the signer. Only the simulation wires its networks today.
- **The proof channel and its frames:** PR 7, `kestrel-wallet::frame`.
- **The wallet's proof verifiers:** S1 and H1, in `kestrel-wallet::proof`.
- **Phrases, keys and addresses:** `kestrel-crypto` (`kdf`, `address`).
- **The `kestrel` binary** is empty (`crates/cli/src/main.rs`).

**Tech stack:**
- Rust and Commonware v2026.11.0: `commonware-p2p` `authenticated::lookup`, `commonware-stream` `Cups` with `Sake`, the tokio runtime, `commonware-cryptography` `ChaCha20Poly1305`, and `commonware-storage` `Metadata`.
- New dependencies are listed under D-6.

## Owner decisions (approved, decision 0054)

- **D-1: signer provisioning (9a; signer spec change, for the owner first).**
  - **The record gains key 3, `UNBOUND`, whose value is empty.** KEY with `UNBOUND` is a provisioned key that is not yet bound.
  - **K7 `provision`:** on an empty partition it draws the key and writes KEY and `UNBOUND` in one write (Writes). It returns the public key and a handle. An existing record is refused.
  - **K8 `bind(c)`:** only on K7's handle. One write removes `UNBOUND` and writes BINDING = (c, 0, 0). An interrupted provisioning is discarded whole, never resumed (spec round 1).
  - **K1 gains step 0:** `UNBOUND` stops the node with "this key is not bound to a chain yet", and the node does not retire the key. Only K1 step 6 starts the engine.
  - **Open gains two corruptions:** `UNBOUND` without KEY, and `UNBOUND` with BINDING.
  - **No API takes a secret.** The README states this as an invariant.
  - **The sim** provisions, builds genesis from the exported keys, then binds, as the devnet does. Its queued draw stays, only so K7 draws each member's seed key (9a ruling, decision 0054).
  - K6 (`rotate-key`, M5) is unchanged.
- **D-2: the devnet's transport before S3 (9b; network D4 and handshake I1–I3, for the owner).**
  - **Both networks** run on CW's `authenticated::lookup` with `Cups<Sake<HandshakeSigner>, ChaCha20Poly1305>` (SAKE `Version::V1`).
  - **Identity:**
    - the composite key under role `handshake`, both halves verified (handshake I1–I3, brought into force now; consensus V8's "always false" is deleted);
    - SAKE's namespace is ctx(handshake, chain_id), which holds the chain ID and protocol version, ‖ a suite label of its own (handshake B2; spec round 1).
  - **Key exchange is X25519 only.** That is the exception, for loopback only (D1 refuses other addresses), until the Commonware release with #6030 and #6031. S3 then replaces only the key exchange, and the devnet is wiped and regenerated (decision 0054).
  - **Root `CLAUDE.md`:** the "Transport" hard rule gains one dated line naming this exception. The line is the owner's edit to approve, in 9b's PR.
- **D-3: devnet files (9b; network D1).**
  - `kestrel devnet init <dir> --validators n` also writes:
    - 4 client keys (decision 0052): client 0 is the load client's, and 1 to 3 are the wallets';
    - `<dir>/devnet.json`, which lists, for each node, its public key, its consensus port and its ingress port, plus the genesis file's name.
  - The client keys are composite keys with role `handshake`, drawn fresh like the consensus keys.
- **D-4: the wallet's chain and nodes on the devnet (9c; wallet-trust X1, for the owner).**
  - A release binary pins its chain (X1); a devnet binary cannot.
  - **Proposed:** `kestrel devnet init` records its directory as the machine's current devnet (one line in `~/.kestrel/devnet`). The wallet takes its chain, its nodes and client key 1 from there.
  - A wiped and re-initialised devnet is a new chain ID. The wallet then says so and starts a fresh history, as X1 already requires after a testnet reset.
  - `--node <i>` picks devnet node i. Without it, the wallet tries the nodes in order within B2.
  - **Guard (owner):**
    - this path exists only in builds with the CLI's `devnet` cargo feature;
    - CI's `release_has_no_devnet` fails if the release build of `kestrel-cli` resolves the feature;
    - in devnet mode, every wallet output, `--json` included, is labelled `DEVNET`.
- **D-5: wallet keys at rest (9c).**
  - The wallet file holds the seeds, encrypted under a passphrase:
    - the key is PBKDF2-HMAC-SHA512 with `PASSPHRASE_ITERATIONS` = 210,000 (the owner's floor, from OWASP; never lower) and a fresh 16-byte salt per write;
    - the cipher is CW's `ChaCha20Poly1305`, under a fresh key per write, so its counter nonce starts at zero safely.
  - Both are already in the dependency tree. The OS key store waits for M2.
  - A wrong passphrase is refused. A file that fails to decode is corruption, and the command stops.
- **D-6: new dependencies (9c; Cargo.toml, owner).**
  - `clap` (derive), for parsing and `kestrel help <command>` with examples;
  - `qrcode` (no default features), for `receive`'s QR code.
  - Copying uses the terminal's OSC 52 sequence, with no clipboard crate.
  - `rpassword` reads the passphrase without echo.
- **D-7: what 9c leaves out.**
  - Out, as the owner set: stake and delegate (M3), checkpoints (F2) and validator setup (M5).
  - Also out:
    - `request` and payment requests, which the owner's list does not name (M2);
    - `--network`;
    - the address-lookalike and dust warnings (M2).
  - A wallet holds one account.
  - **A second wallet on one PC** runs under another `HOME`. Wallets share client key 1, so two wallet commands at once on one devnet are refused ("another wallet command is running").
- **D-8: the PR split.** Each part is one stacked PR of about 400 lines of logic. Codex budgets follow process rule 4.

| PR | Concern | Codex |
| --- | --- | --- |
| 9a | The signer spec change, then provisioning and binding, and the sim's draw deleted | spec 2, code 3 |
| 9b-1 | Identity (I1–I3) and the real networks; `kestrel node start` | spec 2, code 3 |
| 9b-2 | `kestrel devnet init`, the load client, `scripts/devnet.sh`, the CI job `devnet_smoke` | 1 |
| 9c-1 | Wallet trust and storage: E1, E2, E4, W1–W3, X1 and B2 in `kestrel-wallet` | spec 2, code 3 |
| 9c-2 | Wallet keys and files: `create`, `restore` and D-5 | 3 |
| 9c-3 | The commands and the output style: `receive`, `send`, `balance`, `history`, `help` and the flags | 1 |

PR 10's measurement runs after 9b-2, on the devnet, and does not wait for 9c.

## Global Constraints

- **Hard rules unchanged** except D-2's dated transport exception.
- **Network-facing paths:** no `unwrap`, `expect` or `panic!` on paths from network or disk input. Every task is spawned through CW's `Spawner`.
- **Secrets:**
  - the 24 words are shown once, and never written to logs, history, crash reports or `--json`;
  - seeds and keys are zeroized on drop (`zeroize`, as `kestrel-crypto` does).
- **Addresses** are printed in full, in groups of four. Input accepts the grouped form: ASCII spaces are removed before crypto A2 decodes the address.
- **Calm output:**
  - verification prints nothing unless it fails (P1);
  - stale results carry P2's marks;
  - the CLI never says "quantum-safe".
- **`--json`** gives one JSON object per command on stdout, and errors go to stderr with a non-zero exit.
- **Never commit** devnet directories, keys, wallet files or signer records. The script writes under the directory it is given.
- **Files** stay under about 500 lines.

## Review Focus

1. **A crash between `bind`'s two syncs, then init again:** init removes the staging directory and provisions afresh; a bound record is never bound again (K8). Tests: 9a `reopened_record_cannot_bind`, `bind_crash_at_each_sync`.
2. **Ctrl-C or a crash during `wallet create`** after the words are shown but before the file is committed: no half-written wallet, and the next `create` starts over. Test: 9c-2 `create_interrupted_leaves_no_wallet`.
3. **A wrong passphrase, or a truncated or tampered wallet file:** refused, with no partial output. Tampering is reported as corruption, not as a wrong passphrase. Tests: 9c-2 `wrong_passphrase_refused`, `tampered_wallet_is_corrupt`.
4. **The devnet wiped and re-initialised under a wallet:** X1's message, then a fresh history. Old receipts are never shown as this chain's. Test: 9c-1 `new_chain_starts_fresh_history`.
5. **A mistyped or Bech32 (not Bech32m) address in `send`:** refused before any connection, naming the failed check. A grouped address with spaces is accepted. Tests: 9c-3 `send_refuses_bad_address_offline`, `send_accepts_grouped_address`.

---

## 9a: signer provisioning before genesis

### Task 1: the signer spec change (owner approval before Task 2)

**Files:**
- Modify: `docs/spec/signer.md` (the record table, Open, K1, new K7–K8, Test plan);
- Modify: `docs/spec/network.md` (D2's provisioning names K7 and K8). Decision 0051 is not edited: 0054 supersedes its D-2.

- [ ] Write D-1 as rules of 1–2 lines each, each naming its test, at about 400 words in all. Run Codex in spec mode (budget 2), then stop for the owner.

### Task 2: `provision` and `bind` (TDD)

**Files:**
- Modify: `crates/signer/src/record.rs` and its tests;
- Modify: `crates/signer/README.md`.

**Interfaces:**
- Produces:
  - `Record::provision(context) -> Result<Provisioned<E>, Error>`; `Provisioned::public_key(&self) -> CompositePublicKey`
  - `Provisioned::bind(self, chain_id: [u8; 32]) -> Result<(), Error>`, the only way to bind (spec round 2)
  - `Start::Unbound`, K1's step-0 outcome.
- Replaced: provisioning's `Record::create` followed by `new_key(chain_id)` (`retire.rs:44`). K6 (`rotate-key`) keeps `new_key`.

- [ ] Write these failing tests first:
  - `provision_exports_only_the_public_key`: the public key round-trips, and no API returns the secret;
  - `provision_refuses_existing_record`;
  - `unbound_record_never_starts`: K1 returns `Unbound` and the journal stays empty;
  - `bind_writes_binding_once`;
  - `rotate_key_from_unbound`;
  - `unbound_with_binding_is_corrupt`;
  - `unbound_without_key_is_corrupt`;
  - `bind_crash_at_each_sync`;
  - `provision_crash_at_each_sync`;
  - `reopened_record_cannot_bind` (`compile_fail` doctest);
  - `every_write_survives_one_damaged_copy`, extended to K7 and K8.
- [ ] Implement until they pass. Then run `cargo nextest run -p kestrel-signer` and clippy.

### Task 3: the sim provisions like the devnet

**Files:**
- Modify: `sim/src/coded/node.rs` (`provision_record`), `sim/src/coded/ns.rs` (delete the draw queue) and `sim/src/validators.rs`, which builds its keys from `provision`.

- [ ] Provision then bind in `provision_record`; the queued draw makes K7 draw the member's seed key (9a ruling). Adapt `sim/src/scenarios/s5_power_loss/record.rs`'s K6 case, which uses the queued draw today: the rotated key need not be known in advance.
- [ ] Run `cargo nextest run -p kestrel-sim`, alone. Expected: as before, with no scenario changed.

Owner (after 9b-1's rule-3 stop): no `--sync` in M1's `kestrel node start`; real-network sync is M2's (decision 0054).

---

## 9b-1: identity and the real networks

### Task 4: handshake I1–I3 and the network spec (owner approval before Task 5)

**Files:**
- Modify: `docs/spec/handshake.md`: I1–I3 in force now; P1 governs only the key exchange.
- Modify: `docs/spec/consensus.md`: V8 points to I1.
- Modify: `docs/spec/network.md`: D4 states D-2's exception and its end; D1 adds D-3's files.
- Modify: root `CLAUDE.md`: the Transport hard rule gets one dated line.

- [ ] Write the changes, run Codex in spec mode (budget 2), then stop for the owner.

### Task 5: `HandshakeSigner` and the `ValidatorKey` verifier (TDD)

**Files:**
- Modify: `crates/consensus/src/key.rs`.
- Create: `crates/consensus/src/handshake.rs`.

**Interfaces:**
- Produces:
  - `HandshakeSigner::new(CompositeSigningKey) -> HandshakeSigner`, implementing CW `Signer<PublicKey = ValidatorKey>`;
  - `process_chain::set(ChainId) -> Result<(), Error>`.

- [ ] Write the handshake spec's named tests first, and watch them fail:
  - `identity_verify_handshake_role`
  - `identity_rejects_vote_role`
  - `identity_rejects_other_chain`
  - `identity_rejects_unset_chain`
  - `identity_rejects_stripped_half`
  - `handshake_signer_only_handshake_role`
  - `handshake_signer_verifies_under_validator_key`
  - `handshake_signer_is_deterministic`
  - `process_chain_set_once` (all zeros refused)
  - `random_signer_unset_chain_verifies_nowhere`
  - `interim_namespace_differs_from_s3`
- [ ] Implement until they pass.

### Task 6: the networks and `kestrel node start`

**Files:**
- Create: `crates/node/src/net.rs`, which builds the consensus and ingress `lookup` networks from the devnet configuration;
- Create: `crates/node/src/config.rs`, which reads `devnet.json` and one node's directory;
- Modify: `crates/cli/src/main.rs` (`node start`) and `crates/cli/Cargo.toml`.

**Interfaces:**
- Consumes: `engine::engine`, `start::start`, `clients::serve`, `sync::start` and `limits::raise_nofile`, all unchanged.
- Produces:
  - `net::start(context, &Config, signer) -> Networks { consensus, ingress }`, with the channels of `channels`;
  - `config::Node::load(dir, index) -> Result<Node, Error>`.

- [ ] Write the network spec's named tests first:
  - `devnet_config_loopback_only`
  - `start_refuses_other_genesis`
  - `start_never_creates`
  - `nofile_raised_or_refused`
  - `k1_runs_before_the_network`
  - `two_nodes_handshake_over_loopback`: a real tokio runtime with two lookup networks, where a frame arrives and a third key is refused.
- [ ] Implement, then run `cargo nextest run -p kestrel-node -p kestrel-consensus` and clippy.

---

## 9b-2: the devnet

### Task 7: `kestrel devnet init`

**Files:**
- Create: `crates/cli/src/devnet.rs`.

**Interfaces:**
- Consumes: 9a's `Record::provision` and `Provisioned::bind`; `Store::create`; `kestrel_protocol::genesis::{Genesis, chain_id}`; and the test phrase's account keys (`kdf`).
- Produces: `<dir>/devnet.json`, `<dir>/genesis`, `<dir>/node-<i>/` and `<dir>/clients/client-<k>.key`, and the line `~/.kestrel/devnet` (D-4).

- [ ] Write tests first:
  - `devnet_init_admits_w1_sizes`: 4, 7, 10, 13, 16 and 19 are accepted, and 5 and 22 are refused;
  - `interrupted_init_leaves_nothing`;
  - `init_provisions_then_binds`: every record is KEY with BINDING (c, 0, 0), and c is the genesis's chain ID;
  - `init_draws_fresh_identities`: two inits share no consensus or client key, and an existing directory is refused.
- [ ] Implement in the order D2 requires: stage, provision, genesis from the exported keys, bind, stores, then rename.

### Task 8: the load client, `scripts/devnet.sh` and `devnet_smoke`

**Files:**
- Create: `crates/wallet/src/tx.rs`, which moves in the sim's transfer builder (`sim/src/load.rs`, `sign`) as `tx::transfer(key, params, sender, nonce, recent, keys, to, amount, tip) -> Transaction`. The sim, the load client and `send` then share one copy, and the fee comes from `kestrel_execution::ledger::execute::cost`.
- Create: `crates/cli/src/load.rs`, the hidden `kestrel devnet load`. It sends from the test accounts over client 0, at the rate of `sim/src/load.rs`'s `Load::FIRST_SENDS`.
- Create: `scripts/devnet.sh`.
- Modify: `.github/workflows/ci.yml`, adding the job `devnet_smoke` (owner merge).

- [ ] Write the script to D3:
  - init only if `dir` is missing;
  - start n nodes and the load client;
  - trap EXIT and stop them all.
- [ ] Run `devnet_smoke` locally, alone, with n = 4. It passes when:
  - transfers finalize within 60 s;
  - after `kill -9` of one node, a restart rejoins;
  - after a full stop and start, the devnet resumes.
- [ ] Update STATUS. PR 10 can start from here.

---

## 9c-1: wallet trust and storage

### Task 9: the wallet-trust spec for the devnet's chain (owner approval before Task 10)

- [ ] X1 gains one line: a devnet wallet's pinned chain is the current devnet's genesis (D-4). Run Codex in spec mode (budget 2), then stop.

### Task 10: anchors, storage and the commit point (TDD)

**Files:**
- Create: `crates/wallet/src/anchor.rs` (E1, E2, E4 under the genesis committee, L = 2⁶³);
- Create: `crates/wallet/src/store.rs` (W1–W3: CW `Metadata` plus content-addressed objects; X1);
- Create: `crates/wallet/src/budget.rs` (B2).

**Interfaces:**
- Produces:
  - `Anchor::accept(&mut self, bundle: &Bundle, now) -> Result<Accepted, Reject>`
  - `WalletStore::open(dir, chain) -> Result<WalletStore, Error>`
  - `WalletStore::commit(change) -> Result<(), Error>`
  - `Budget::charge(bytes, verifications) -> Result<(), Exceeded>`

- [ ] Write the spec's named tests first, and watch them fail:
  - `accept_rejects_lower_height`
  - `accept_same_height_other_digest_alarms`
  - `accept_requires_epoch_of_committee`
  - the W2 and W3 recovery tests
  - `new_chain_starts_fresh_history`
  - `bad_node_skipped`
- [ ] Implement until they pass. Then run `cargo nextest run -p kestrel-wallet` and clippy.

---

## 9c-2: wallet keys and files

### Task 11: `create` and `restore` (TDD)

**Files:**
- Create: `crates/wallet/src/keys.rs` (the encrypted seed file, D-5);
- Create: `crates/cli/src/wallet.rs` (`wallet create` and `wallet restore`).

**Interfaces:**
- Consumes:
  - `kdf::Phrase::from_entropy`, `parse` and `seed`;
  - `account_spending_key`, `account_recovery_key`;
  - `Address::wallet_account`.
- Produces:
  - `Keys::create(dir, passphrase, spending: &Phrase, recovery: Option<&Phrase>) -> Result<Address, Error>`
  - `Keys::open(dir, passphrase) -> Result<Keys, Error>`

- [ ] Write tests first:
  - `restore_matches_kdf_vector`: the `kdf.json` account phrase gives `addresses.json`'s address;
  - `wrong_passphrase_refused`;
  - `tampered_wallet_is_corrupt`;
  - `create_interrupted_leaves_no_wallet`;
  - `phrase_never_logged`: the words appear in no log line and no `--json` output;
  - `passphrase_iterations_pinned`: `PASSPHRASE_ITERATIONS == 210_000`, and a file written with fewer iterations is refused.
- [ ] Implement:
  - `create` shows the 24 words once, asks for 3 of them back, then offers the separate recovery phrase;
  - `restore` takes 1 or 2 phrases.

---

## 9c-3: the commands and output style

### Task 12: `receive`, `balance`, `history` and `send`

**Files:**
- Create in `crates/cli/src/`: `receive.rs`, `balance.rs`, `history.rs`, `send.rs`, `output.rs` (grouping, P2 marks and `--json`) and `client.rs` (the ingress connection, D-4);
- Create: `crates/cli/src/devnet_trust.rs`, behind the `devnet` feature: D-4's path and the `DEVNET` label.
- Modify: `.github/workflows/ci.yml`, adding `release_has_no_devnet`, modelled on `release_has_no_test_utils`.
- Modify: `crates/cli/README.md`, which holds the output style.

**Interfaces:**
- Consumes:
  - 9c-1's `Anchor`, `WalletStore` and `Budget`;
  - `frame::Outstanding`;
  - `proof::StateProof::verify`, `ReceiptProof::verify`;
  - 9b-2's `tx::transfer`, and `cost` for the fee (execution F2). `recent` is the newest verified header's digest (V2).

- [ ] Write snapshot tests first, with the output exact:
  - `receive_groups_of_four`
  - `all_nodes_fail_screen`
  - `stale_old_header`
  - `stale_clock_behind`
  - `send_refuses_bad_address_offline`
  - `send_accepts_grouped_address`
  - `send_confirms_full_address_and_fee`
  - `nonce_advanced_unconfirmed` (H3)
  - `trust_node_marks_unverified` (A1)
  - `help_has_examples`, one per command
  - `devnet_outputs_labelled`: every command's text and `--json` output in devnet mode carries `DEVNET`
  - `release_has_no_devnet`: the CI job, checked once by building it with the feature and watching it fail
- [ ] Implement:
  - `send` confirms the full address and fee, sends to every node (T1), and waits for the receipt (H2): `Sent ✓`, or P3's lines;
  - a new account's first send carries its keys, and the wallet sends one at a time until that first one commits (T1).
- [ ] Add the devnet end-to-end to `devnet_smoke`:
  - restore the test phrase, then `create` a second wallet under another `HOME`;
  - `send` between them;
  - each `balance` and `history` shows the payment as verified.
- [ ] Update STATUS, then stop at the end of PR 9.
