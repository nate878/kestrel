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

---

# Round 2: Codex re-review at `36ec2a5`

Saved verbatim on 2026-12-08.

**Verdict — reject.** At `36ec2a5`, K0/K3 handle ordinary same-chain power loss under A1, and C6 requires rebinding before successor signing. C2 authenticates reporters, counts frozen weight once and anchors certificates at the checkpoint. C4–C5 require ordered R1/R2 application by owner and importers. D4’s kind bytes, conflict table and canonical decoding match the cited sources. Decision 0009 resolves the signature blocker. F1 remains open until before M5. [Reviewed changes](https://github.com/nate878/kestrel/compare/33ac5ba..36ec2a5)

| Severity | Rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Blocker | J4, question 10 | **Stop on conflicting own votes.** The restored flags prevent another same-kind vote, but the pair already contradicts X1/X2. F1 covers torn-page ambiguity only. | Replay keeps the first notarize proposal, records only a finalize flag, and skips artifacts at or below the configured floor. A conflicting certificate can also trigger the notarize warning. [Slot](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/consensus/src/simplex/actors/voter/slot.rs#L105) · [Round](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/consensus/src/simplex/actors/voter/round.rs#L806) · [Floor](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/consensus/src/simplex/actors/voter/actor.rs#L1129) | Compare **own vote artifacts** per retained section before floor filtering or voting. Test conflicting pairs in both orders and a benign vote/certificate mismatch. |
| High | K1, AR3, T2/T5 | Earlier-epoch joint rollback escapes detection. | With handoff `e` intact, restored BINDING at `e−1` and journal `e` missing, K1 steps 5–6 both pass. Restoring the handoff too can re-enter `e−1`. | Correct the test expectations and document this additional gap unless an independent durable record detects it. |
| High | K1, C6 | Adoption can erase a retirement trigger or falsely retire a healthy key. | C6 resets `voted` without checking the predecessor journal. K1 needs the successor genesis to recognize the replaced chain, but its persistence relative to BINDING is unspecified. | Check predecessor eligibility first. Persist the verified genesis before rebinding and specify idempotent recovery between writes. |
| High | C2–C3 | An older signed report can displace a higher certificate. | Reports identify the chain but omit the restart declaration. Arrival order decides replacement. | Sign the declaration ID, retain the highest verified certificate, and enforce both input caps before cryptographic work. |
| High | K5–K6 | Direct `rotate-key` can miss interrupted cleanup. | K6 says “for any existing key,” but the retirement marker has no KEY. Retiring KEY-without-BINDING also leaves no marker after the first sync. | Persist a marker in both cases. Resume cleanup from either entry point and test direct rotation before startup. |
| Medium | A2, D2/0007 | Two claims exceed their mechanisms. | Guest sysfs cannot establish host USB ancestry. `signer.md:54,220` still permits consensus-key handshake signatures despite 0007’s “votes only.” | Scope USB detection to guest-visible devices. Align handshake key ownership with 0007. |
| Medium | T7, T13–T15 | Every numbered rule references planned coverage. The finalize pass criterion lacks a reliable ordering check. | File timestamps cannot establish when a durability barrier returned. | Record successful block-sync completion and finalize emission in one ordered trace. |

Test execution and physical Linux/WSL2 power-loss behavior are **unverified**.

---

# Round 3: Codex re-review at `e79003e` (after the scope cut)

Saved verbatim on 2026-12-08. The owner ruled that the merge criterion counts only votes released from the process, so this round passes. The follow-ups were applied before merge.

**Verdict — reject under the stated “never signs” merge rule.** At `e79003e`, one honest-crash case allows the signer to compute two conflicting votes. The first signature never leaves the process. If the merge criterion counts only votes released from the process, I found no merge blocker. [Reviewed diff](https://github.com/nate878/kestrel/compare/36ec2a5..e79003e)

| Severity | Blocks merge | Rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|---|
| High | Yes | J1, D4, X1 | A crash can erase an already-signed decision before the journal records it. | `state.rs:754` signs notarize A. `actor.rs:685–692` appends it afterward. A crash between those operations respects A1. On recovery the leader can propose B in the same view and sign it. J1 still prevents publication of A. [Signing](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/consensus/src/simplex/actors/voter/state.rs#L754) · [Append](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/consensus/src/simplex/actors/voter/actor.rs#L685) · [Reproposal](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/consensus/src/simplex/actors/voter/actor.rs#L782) | To guarantee the stated property, durably record and replay the vote decision before invoking `sign`. Test the crash boundary at the signing call. |
| follow-up | No | J4, Patch 4 | Patch 4 closes the earlier finding for views replay restores. Retained conflicts at or below the configured floor remain unchecked. | `actor.rs:1129–1133` skips those artifacts before `Round::replay`. [Floor check](https://github.com/commonwarexyz/monorepo/blob/2a4fd93/consensus/src/simplex/actors/voter/actor.rs#L1129) | Qualify the blanket conflict-stop claim in `signer.md:349` and T14 to match J4’s scope. |
| follow-up | No | K5–K6, R3 | K5’s unconditional exit conflicts with K6 continuing to generate a replacement. Its message also promises rotation during M2. | `signer.md:284,290–300`. | Return to the caller after scrubbing. Let startup exit and `rotate-key` continue. Give M2 operators the sit-out/reset message. |
| follow-up | No | Scope, patch list | Some design references still assign coordinated restart to the signer, and two changes are called Patch 4. | Design lines 119, 392 and 408. No remaining R/H rule depends on coordinated restart. | Mark the restart references M4-only and remove the patch number from future batch spreading. |

K0 makes the handoff durable before epoch activation. K3 records the epoch after the first durable vote. I found no A1 crash path through those checks that falsely retires a healthy key. Once K5’s marker is durable, startup and direct `rotate-key` both specify completion of the scrub.

D1/D4 specify deterministic signing and canonical decoding. A2 tests the data directory under Linux or WSL2. All **26** remaining numbered rules reference planned tests. The finalize pass bar orders `block_durable` before `finalize_sent` for the matching digest. Patch 4 implementation, test execution and hardware power-cut behavior are **unverified**.
