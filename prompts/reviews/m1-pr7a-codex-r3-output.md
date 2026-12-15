**Verdict: approve with fixes.** The round-2 High is resolved. The proof task makes one nonblocking Commonware `send` attempt per reply. No held-reply path or `sleep_until` retry remains.

The 67-entry cap includes frame assembly and marshal lookups. Commonware re-exports Tokio’s bounded `mpsc`, so ingress holds 64 queued jobs plus two active builders. I found no lock inversion or store write under a read guard. Store failures and builder halts reach the engine, and Commonware supervision cancels its descendants on exit or abort. Builders refuse an empty store slot. Marshal’s height lookup and the coded payload’s block digest match Y6 and E2. D-2 preserves deterministic, nonce-ordered proposals and leaves block validation unchanged.

| Severity | File or rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| Medium | `clients.rs:13–16,218–224` | Slow lookup isolation is narrower than documented. | Marshal awaits `GetFinalization` inline in its single actor (`marshal/core/actor.rs:525–544,892–896`), so one slow archive read delays every later bundle lookup. At 67 pending answers, even requests that need no lookup wait or drop. The test stalls only one independent mock future. | Document both limits. At saturation, keep draining frames and return `busy` without queuing more work. |
| Low | Network C1, decision 0052 D-4 | The quota text overstates delivery. | Authenticated receive waits for quota, while `Sender::send` skips over-quota recipients. Variable processing time can bunch replies even when a client sends its next request only after receiving the previous reply. | Distinguish inbound throttling from outbound drops and remove the multiple-outstanding qualification. |
| Low | Storage P5 test citation | “Or none” conflates missing and malformed evidence. | `bundle_finalization_names_the_anchor` supplies malformed bytes. `busy_without_finalization` confirms that absence returns `busy` and leaves serving enabled. | Say “malformed finalization.” |

**Missing tests**

- Hold frame assembly pending through saturation and assert the 67-entry cap. `answers_in_flight_bounded` passes with the cap removed.
- Exercise a real post-genesis marshal bundle for both state and receipt. `engine_serves_clients` passes with an always-`None` lookup.
- Isolate transaction, verifier, and builder failures, then check engine shutdown and task cancellation. The current empty-slot test can pass through the verifier alone.
- Use same-nonce candidates whose raw-tip and tip-per-byte rankings differ, and exhaust the verifier budget through the transaction channel.

Test execution is **unverified**. This was a source review.