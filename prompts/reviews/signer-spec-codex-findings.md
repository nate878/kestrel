# Codex review: signer spec, PR #4 at `33ac5ba`

Saved verbatim on 2026-12-08. The owner's decisions on it are recorded in decisions 0004, 0007, 0008 and 0009 and in `docs/STATUS.md`.

---

**Verdict — reject.** O1 remains open. The draft conflicts with two fixed rules, and the restart procedure cannot establish which operators supplied quorum weight. I reviewed Kestrel PR #4 at `33ac5ba` against Commonware `2a4fd93`. The named Kestrel tests are plans. Runtime behavior on home hardware is **unverified**. [Kestrel PR](https://github.com/nate878/kestrel/pull/4) · [Commonware pin](https://github.com/commonwarexyz/monorepo/tree/2a4fd93)

The pin supports sync-before-publication for first votes, timeout recovery after committee-wide shutdown, and X1–X3’s construction gates. D1 is permitted. RFC 10073 §3.2 delegates signing to ML-DSA, §10.2 adds no randomness requirement, and FIPS 204 §3.4 permits deterministic signing with the side-channel caveat recorded in AR6. [RFC 10073](https://www.rfc-editor.org/rfc/rfc10073.html#section-3.2) · [FIPS 204](https://doi.org/10.6028/NIST.FIPS.204)

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Blocker | R1, R4, C5 | Authority and release signatures violate the fixed signature format. | `CLAUDE.md:26` requires RFC 10073 and verification of both halves for **every** signature. `signer.md:107,143` specifies standalone SLH-DSA. | Use the required composite for both roles and update the byte layouts. |
| Blocker | J4, AR2, decision 0004 | Recovery can discard durable votes and return success despite the corruption-stop rule. | CW’s regression syncs 15 items, damages an interior page, recovers seven and finishes successfully. Recovery processes each section independently. [Fixture](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/journal/segmented/variable.rs#L1062) · [Result](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/storage/src/journal/segmented/variable.rs#L2356) | Keep signing blocked wherever the committed prefix cannot be established. AR2 alone cannot satisfy `CLAUDE.md:31`. |
| High | K1, K3, T5 | Epoch-boundary crash safety is **unverified**. A nonempty, rolled-back same-epoch journal also passes K1. | Post-vote BINDING avoids false retirement before the first journal sync. No rule makes the handoff establishing `e` durable before voting in `e`. Step 4 checks only blob presence. | Persist the handoff before engine activation. Require independent evidence to detect prefix rollback or record that gap explicitly. |
| High | K1 step 2, C6 | Key carry-over lacks a durable one-way transition. | Until K3 lands, the old binding still permits old-chain startup. K3’s “older epoch” condition can also skip rebinding from a high old epoch to epoch zero. | Before enabling signing, atomically bind the healthy member key to the verified successor with “no vote yet.” Use the full chain ID for its journal. |
| High | C2–C3 | Report quorum is unverifiable. | A transferable certificate identifies its signers. It does not identify the operator submitting the report. Handoff lists have no input bound. | Authenticate each reporter, count each frozen weight once, anchor proofs at a trusted checkpoint, and bound bytes and verification work. |
| High | R2–R3, C4–C5 | Restart can lose the permanent key fence. | C4 preserves the key set “unchanged” while installing replacements. C5 omits rotation validation. Duplicate keys can pass separate checks against the same export. | All importers must verify predecessor linkage and apply unique, canonically ordered rotations sequentially, updating sequence, pending key and ever-registered set before committee freeze. |
| High | A2 | Native Windows cannot run the cited backend. The cache check also reads the wrong property. | CW imports Unix `FileExt` unconditionally. `UserDefinedPowerProtection` describes configurability. [CW source](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/runtime/src/storage/tokio/blob.rs#L23) · [Microsoft](https://learn.microsoft.com/en-us/windows/win32/api/winioctl/ns-winioctl-storage_write_cache_property) | Gate Windows voting on a supported backend and actual directory-durability testing. On Linux resolve every backing device beneath stacked mounts. |
| High | J1–J4, D4 | Several citations promise more than the code. | Nullify retries re-sign without appending (`actor.rs:603–616`). `state.rs:765–769` guards finalize only. Replayed finalizes never compare proposals (`round.rs:833–845`). D4’s slot includes kind, excluding its own nullify/finalize case. | Correct the guarantees. Define conflicts by verified subject and kind pair. Require canonical point decoding because ZIP-215 byte round-trips preserve input. |
| High | K5–K6 | Interrupted retirement can leave KEY in the older metadata copy. | After the first deletion sync, K1 sees no KEY and skips the second scrub. K6 also leaves the predecessor’s BINDING unspecified. | Resume interrupted cleanup before provisioning. Install each replacement with a fresh binding. |

**Missing tests**

- Cut committee power around handoff, first vote, binding and successor adoption. Check key survival and old-chain refusal.
- Interrupt both retirement syncs. Exercise nonempty rollback, conflicting replay and disk-full failures.
- Verify alternate encodings never slash, nullify/finalize does, and old-chain votes and transactions fail on the successor.
- Reject duplicate reporters, oversized histories and conflicting restart rotations. Assert no finalize before execution and durable block storage.

**Simplify.** Use one conflict table for D4 and consensus, and one rotation transition for transactions and restart import. Specify the omitted vote-kind byte from CW `types.rs:227–242`.
