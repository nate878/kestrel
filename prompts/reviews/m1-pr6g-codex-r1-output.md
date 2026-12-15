**Verdict: approve with fixes.** No High findings. Runtime results and the reported mutation controls are unverified in this read-only review.

| Severity | File:line or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `m1_signer.rs:189–236`, K1 step 6 | The retirement test proves K1 acts before engine launch. Task 9 also requires a real replay below the floor. | `start_only` runs neither replay nor the floor filter in CW `voter/actor.rs:1167`. The K3 recovery case checks BINDING after another vote, which can itself repair it. | Replay a durable own vote below an asserted floor, stop before a fresh vote, then delete the journal. Check BINDING before fresh voting. |
| Medium | `s5_power_loss/record.rs:78–95,182–209`, P1 | Startup can hide a wrong recovered record. The shrink and timing coverage is incomplete. | K1 can repair stale K3 BINDING or redo K5, yielding the expected outcome. Proper K5 tears retain the old blob length. K6 starts the peers between halt and cut. | Compare recovered KEY and BINDING with the two expected states before K1. Include a retained-resize tear and put the cut immediately after halt. |
| Low | `ns.rs:296–325`, D-1 | The hook counts storage barriers, including repair. | Pinned CW `metadata/storage.rs:392–393,428–570` gives one barrier per changed copy and zero for a no-op. `normalize:239–240` adds a barrier on repair. The armed fixtures begin with valid copies. | Document the counting scope and fixture precondition. |
| Low | `node.rs:90–97`, D-2 | Provisioning checks the generated public key. Persisted key identity is inferred. | CW Metadata creation takes no RNG draw, K6 consumes one exact fill, and current callers provision with the member down. Any sibling `try_fill_bytes` could consume queued bytes if provisioning became concurrent. | Scope the draw to the provisioning context and verify the reopened key. |

The P1 outcome table matches the tested cuts. J4’s complete undecodable item is valid, and pinned CW propagates its decode error without truncating it, supporting D-4’s persistence proxy. D-3’s failed delivery exercises the shared fatal signal in `StoreTask::ask`; prune-specific propagation remains untested. D2’s missing-record cases check refusal after voting. Unarmed namespace forwarding introduces no nondeterministic input I found. PR 9’s genesis/key circularity is real, and decision 0051 flags the provisioning API choice.

**Missing tests**

- Below-floor engine replay followed by journal loss, and interrupted K1 syncs checked against actual durable journal entries.
- Pre-K1 record-state comparison for every P1 cut, including a retained shrink.
- A failing retention prune that resolves `Running::stopped()` with `Fatal`.