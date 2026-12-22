# M1 PR 10 and M2 PR 1 plan: Codex findings and responses

Spec round 1 of 2. Output: `m2-pr1-plan-codex-r1-output.md`. Verdict: reject, 2 Highs.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | D6: a validator archive is a copy of a bound key; imported twice (or after a crash before the source is removed) it votes twice. | Yes. K1 starts any consistent bound record with `voted = 0`; nothing detects a second copy before M3 (AR2, AR3). | **For the owner (plan P-8):** (a) a dated devnet exception, export with a `moved` marker first, or (b) provision on the final host (K8 after restart, M2's O1 design). Until the owner rules, M2-1c builds only the wallet's export and import. |
| 2 | High | D1: a build without `devnet` would bind `0.0.0.0` with CW's IP check off. | Yes (CW `listener.rs` binds the given address; bypass skips the IP filter). | **Fixed in the spec:** only a devnet build with a non-loopback host binds `0.0.0.0` and turns the IP check off; any other build binds `127.0.0.1` with the check. |
| 3 | Medium | D1: IPv6, port pairs, `65535 + 1`. | Yes. | **Fixed:** IPv4 only, ports at most 65,534, no overlapping pairs on one host. |
| 4 | Medium | D5: aggregate budgets, remapped ports, partial mappings, reachability claims. | Yes. | **Fixed:** 2 s per request, 64 KiB per reply, 15 s per attempt; other external ports or one port only is removed and failed; renew retries; `node check` reports the mapping and each TCP connection separately and claims reachability only from the mapping. |
| 5 | Medium | D6/P-9: the wallet would still look for client 1; import limits and publication. | Yes (`devnet_trust.rs` locks client 1). | **Fixed:** the selector records the client; import limits (4,096 members, 1 GiB), an `import-unfinished` marker, checks before the selector is written durably. |
| 6 | Medium | D7: faucet nonce races; Task 2 has no acceptance criterion. | Yes. | **Fixed:** up to 3 rebuilds with the next nonce; Task 2 keeps H2's `✔` and `devnet_smoke` step 5. |
| 7 | Medium | macOS durability: CW uses `fsync` (`sync_all`) on macOS, not `F_FULLFSYNC`. | Yes (`blob.rs`). | **For the owner (plan P-12):** accept for devnet test keys, stated in the guide; fix upstream before any non-devnet macOS validator. |
| 8 | Low | CLI contracts: `clap_complete` approval, DEVNET labels, "last finality" wording, `--yes`. | Yes. | **Fixed:** P-4 keeps `DEVNET`, shows the verified block's age; `--yes` removes nothing; `clap_complete` stays P-2 for the owner. |
