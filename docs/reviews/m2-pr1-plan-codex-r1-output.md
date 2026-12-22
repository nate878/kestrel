# M2 PR 1 plan: Codex spec round 1 output (verbatim)

**Verdict: Reject.** D6 permits reuse of a copied consensus key, and D1 fails to enforce B1’s loopback boundary in builds without `devnet`. Both need spec fixes before implementation. The diff is documentation-only and proposes no change to quorum, vote encoding, execution, or finalization ordering.

| Severity | File:line or spec rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | D6 / P-8, signer K1/K5/K7, AR2/AR3 | A validator archive can produce two voting instances, even if export successfully deletes the source. A crash before deletion or a concurrent start also leaves a reuse path. | K1 accepts a consistent bound record with `voted = 0`. Pinned CW journal initialization scans existing blobs and can open an absent partition as empty (`manager.rs:280–300`). AR2/AR3 document detection limits. M3 evidence requires conflicting votes. | Defer reusable validator archives. For this devnet, provision the key on its final host before binding it to genesis. Keep wallet access export. |
| High | D1 / B1 / P-5 | Validating configured hosts leaves the non-devnet listener exposed when it binds `0.0.0.0` with IP checks disabled. | Pinned CW `listener.rs:214–219,245–258` binds the supplied address and skips the registered-IP filter on bypass. `tracker/record.rs:251–260` then accepts an eligible key regardless of source IP. | Gate wildcard binds and bypass on `devnet`. Require actual loopback binds and literal loopback dial targets without the feature. Scope the B1 exception explicitly against handshake N1/W1. |
| Medium | D1 / P-5 | Endpoint grammar and compatibility are incomplete. IPv6 is admitted by “IP” but the listener is IPv4. Adjacent base ports collide, and `65535 + 1` overflows. | Existing `config.rs:149–155` rejects duplicate ports. Pinned CW `dialer.rs:120–128` collects resolved addresses and chooses one without filtering by listener family. | Specify IPv4 and bounded A-record resolution for this slice, checked port pairs, collision rules, and preservation of existing loopback port pairs. |
| Medium | D5 / P-6–P-7 | One timed request leaves aggregate work unspecified. A public gateway mapping or successful TCP connect can overstate reachability. | D5 omits budgets for discovery, HTTP bodies, retries and peer probes. P-7’s success label precedes any external probe. Remapped ports may differ from advertised ports. | Set numeric budgets, require advertised ports to match, define partial-map cleanup and lease failure, and report “mapping obtained” separately from TCP results for each port. |
| Medium | D6 / P-9, wallet-trust X1b/X1e | Importing client 2 and writing a selector leaves the wallet looking for client 1. Partial or malformed imports lack a publication rule. | `devnet_trust.rs:82–105` reads and locks client 1. D6 only checks archive member type and path. | Validate the selected client against `devnet.json` and use it for both locking and authentication. Cap entries and expanded bytes, reject duplicate paths, and publish the selector durably after validation and directory sync. |
| Medium | D7 / P-10, Task 2 | The faucet can race for one shared nonce across hosts. Send optimization has no explicit acceptance criterion preserving verified success. | `send.rs:151–186,224–225` requires the matching verified receipt and saves it before reporting success. | Specify amount and insufficient-funds errors, bounded nonce-conflict behavior, and an explicit regression criterion for verification and saving. |
| Medium | Task 4 / Task 10, signer A1–A2 | macOS CI and macOS validator durability have different acceptance criteria. The signer spec covers Linux and WSL2 Linux filesystems. | Pinned CW `blob.rs:166–175` uses `sync_data` on Linux and `sync_all` elsewhere. Native Windows validator behavior, macOS power-loss durability, and router library bounds are **unverified**. | Specify the supported validator storage and crash checks for the MacBook, and test WSL2 gateway behavior separately. |
| Low | P-2–P-4 / P-11 | CLI contracts remain underspecified. | `clap_complete` is pending approval. X1e requires DEVNET labels. P-4 calls proposer timestamp “last finality.” P-11 leaves `--yes` deletion behavior open. | Record dependency approval, preserve labels and JSON, display verified block age, define partial results at the deadline, and specify `--yes` behavior. |

**Missing tests**

- Real binary feature matrix covering wildcard binds, LAN dial rejection, wrong chain/key, and stripped signatures on both networks.
- Crash and concurrent-start regression proving an exported validator key cannot start twice.
- Malformed and oversized imports, selector crash recovery, and an authenticated client-2 query.
- Partial and remapped leases, cumulative timeout, and two-host sleep/rejoin on the supported platforms.
- Faucet nonce contention and send rejection of an invalid or mismatched receipt.

**Simplify**

- Reuse the verified state query for status and home, and use a monotonic timer for the loopback regression. CI run attribution is **unverified**.
