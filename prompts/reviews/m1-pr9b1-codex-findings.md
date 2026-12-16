# M1 PR 9b-1: Codex findings and rulings

## Spec round 1 (of 2): reject, with 1 High, 1 Medium and 2 Lows

| Finding | Ruling |
|---|---|
| H: K1 before the chain check can retire a healthy key, and D2 omits the sync path. | **Fixed:** D2's order is stores and their chain check first, so a wrong genesis stops the node before K1 can retire. Then K1, before either network; then the networks; then the syncing start if the stores were lost; then the engine after AP6. `start_refuses_other_genesis` now checks that the voter's key survives. |
| M: `Random` leaves signing undefined before the chain is set. | **Fixed:** I2 signs exactly I1's message. A `Random` signer signs under the process chain, or under the all-zero chain ID while none is set, which no genesis hashes to. No Kestrel path constructs one. |
| L: two cutoff phrases; B3 has no evidence; B2's bytes differ from plan D-2; CUPS V1 is not pinned. | **Fixed:** "until S3 lands" throughout, and CUPS V1 is named. B3 cites network D1 (fresh keys, and refusal of an existing directory). Plan D-2 now gives B2's layout: ctx(handshake, chain_id), which holds the chain ID and version, plus a suite label of its own. |
| L: repeated rules and stale wait text. | **Fixed:** O-N1 is shortened to a pointer. crypto's `handshake` row notes that the identity is in force from 9b. STATUS's wait text is updated when #105 merges (ledger). |

## Spec round 2 (of 2, the last): reject, with 1 High, 1 Medium and 2 Lows. Stopped under process rule 3.

The High is in network D2's start order again, the second round in a row there. The work stops, and the design goes to the owner with a simpler option. Nothing below is fixed yet.

| Finding | Status |
|---|---|
| H: D2 blocks the syncing start (decision 0053 D-5, PR 9's `--sync`). The handshake needs a key K1 authorized; K1 step 3 retires on a chain mismatch; and with the stores lost there is no store to check the configured genesis against before K1. | **Waiting for the owner.** Options are in STATUS and in the report. |
| M: the zero-chain fallback for `Random` signers; permanent rejection is unverified. | Waiting; it depends on the High's outcome. |
| L: B3's evidence misses the reset guarantee. | Waiting. |
| L: D4 duplicates B1–B3; O-N1's verifier wording; CW citations in I1–I2. | Waiting. |

## The owner's ruling, and the fixes (no further spec round; the budget is used)

- **The High: option A (decision 0054).** There is no `--sync` in M1's `kestrel node start`. D2 has one path: the stores and their chain check, then K1, then the networks, then the engine. A node whose stores are lost stops. Real-network sync moves to M2.
- **The Medium is fixed:** I2 signs I1's message deterministically. A `Random` signer with no process chain signs under the all-zero chain ID, which I3 now refuses as a process chain. New tests: `random_signer_unset_chain_verifies_nowhere`, and `process_chain_set_once`, which also refuses all zeros.
- **L (B3's evidence) is fixed:** D1 says that init refuses an existing directory. New test `init_draws_fresh_identities`: two inits share no consensus or client key.
- **L (duplicates and citations) is fixed:** D4 is a pointer to B1–B3. The CW citations moved from I1–I3 to decision 0054.

## Code round 1 (of 3): reject, with 2 Highs, 3 Mediums and 1 Low

| Finding | Ruling |
|---|---|
| H: receive queues exceed C2's 320 MiB. CW retains 4 peer sets by default, and every channel's mailbox is sized for all of them. | **Fixed:** `net::config` sets `tracked_peer_sets` = 1. The ingress network tracks only the node itself, with the clients as secondaries; validators do not meet there. C2's arithmetic counts the node itself on ingress, as CW does: `INGRESS_PEERS` = 5, 212,604,928 bytes. `queues_within_c2` ties the real configuration to C2's numbers. The C2 text, the README and `message_limits_cover_every_kind` are updated. |
| H: Windows CI builds a command that is Unix-only. | **Fixed:** `kestrel node` and its module are `cfg(unix)`; on Windows the node runs under WSL2. Not checked locally (no Windows target installed); CI checks it. |
| M: the consensus allowlist trusts keys from disk without checking them. | **Fixed:** before either network starts, `committee_matches` checks that every configured consensus peer is a genesis committee member, and that this node's entry is K1's key. Test: `config_keys_must_match_the_committee`. |
| M: an oversized configuration panics in CW's `track`. | **Fixed:** `network` counts the distinct peers, the node itself included, and returns an error. Test: `oversized_peer_set_refused`. |
| M: the K1 test can miss an early bind. | **Fixed:** the ports are probed while the runtime still runs every task it started. |
| L: the genesis file could be reached through a symlink. | **Fixed:** the genesis must be a regular file, not a link (`symlink_metadata`). This is tested on Unix. |

## Code round 2 (of 3): reject, with 1 High, 3 Mediums and 1 Low. Stopped under process rule 3.

The High is the Windows build again, the second round in a row. Round 1's source gate (`cfg(unix)`) did not remove the dependency: CW's storage, which `kestrel-node` pulls in, does not build on Windows (decision 0008). The work stops; the simpler design goes to the owner. Nothing below is fixed yet.

| Finding | Status |
|---|---|
| H: Windows CI still builds Unix-only storage through `kestrel-cli` → `kestrel-node`. | **Waiting for the owner.** Proposed: `kestrel-cli` joins the Windows CI job's Linux-only list, beside node, signer and wallet (decisions 0008 and 0019: they run under WSL2 on Windows). The `cfg(unix)` gate is then deleted. The alternative is target-gated dependencies in `kestrel-cli`, which 9c's wallet commands would need again. |
| M: the start API takes the handshake chain from `Node.chain`, not from the chain K1 checked. | Waiting. Fix: use `running.chain_id`. |
| M: duplicate configured ports panic in CW's listener. | Waiting. Fix: refuse duplicates when the config is loaded. |
| M: the K1 test can miss a network spawned early. | Waiting. Fix: assert that the network entry point was never called. |
| L: C2's test checks the config's fields, not the receivers' capacity. | Waiting. |

## The owner's ruling, and the fixes (test-first)

- **The High: option A (decision 0054).** `kestrel-cli` joins the Windows CI job's Linux-only list; the `cfg(unix)` gate is deleted.
- **M (the handshake chain) is fixed by deletion:** `Node.chain` is gone. `run` takes the chain from `running.chain_id`, the chain the stores' check and K1 used.
- **M (duplicate ports) is fixed:** `Devnet::parse` refuses two listeners on one port. `duplicate_ports_refused` fails if the check is removed.
- **M (the K1 test) is fixed:** a test-only counter records every network built, and `k1_runs_before_the_network` asserts that it is 0 after the stop.
- **L (C2's test) is fixed:** `queues_within_c2` starts the real networks and reads each receiver's `capacity()`: burst × `max_peers` per channel. Those frames at their network's `MAX_MESSAGE` sum to `Limits::queued()`.

## Code round 3 (of 3, the last): approve with fixes, no High

Run on `2ffe4d8` after the sim suite passed there (84 of 84, 394.5 s). Verbatim in `m1-pr9b1-codex-r3-output.md`. All fixed, test-first; no further round (the budget is used).

| Finding | Ruling |
|---|---|
| M: the consensus peers need only be a subset of the committee, and consensus secondaries are unchecked. | **Fixed:** `committee_matches` requires the configured consensus peers to be exactly the genesis committee and the consensus secondaries empty. `config_keys_must_match_the_committee` gains both cases (failed before the fix). |
| M: a missing node directory is created by CW's storage; an occupied port panics in CW's listener. | **Fixed:** `Devnet::node` refuses a node directory that is missing or a link, so the runtime never creates one (`devnet_config_loopback_only`, failed before the fix). `net::network` binds the listening address once before CW does and returns the error (`occupied_port_refused`, failed before the fix). Another process can still take the port in between; CW's panic then stops the node (decision 0047). |
| M: B1's cross-chain case tests only the namespace, with no positive controls. | **Fixed in part:** `two_nodes_handshake_over_loopback` adds controls: a node that tracks C and D receives both frames under CHAIN's namespace, so C was refused only for being untracked and D only for its chain's namespace. **Answered:** the process chain is set once per process (I3), so a peer signing under another process chain needs a second process; that the identity's signature is chain-exact is proved by the I1 unit test `identity_rejects_other_chain`. |
| L: the genesis symlink check races its open. | **Fixed:** the genesis is opened once with `O_NOFOLLOW` and checked on that descriptor. |
| L: network and configuration errors are reported as an invalid genesis. | **Fixed:** new `Stop::Network` ("the node cannot start its networks: …") for the committee check, the process chain, the handshake key and the networks. |
