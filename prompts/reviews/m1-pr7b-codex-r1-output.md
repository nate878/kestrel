**Verdict: Reject.** The recorded healthy n=7 T10/T11 run for the committed ingress path failed the existing payment bar. The uncommitted ingress change and its rerun are unverified.

| Severity | File / rule | Issue | Evidence | Smallest fix |
|---|---|---|---|---|
| High | `load.rs:274–305` / T10–T11 | The load change alters throughput and block composition. | The local comparison logged 5,790 → 2,133 committed payments, 13.80 → 6.72 Mbps max validator upload, and payment p50 389 → 6,422 ms against 500 ms. At n=13, client fan-out needs at least 83 Mbps against 50. CW’s `transmitter.rs:309–320` also delays sends to preserve arrival order. The 512/s quota is per recipient. Bursts or store waits can delay slots, though the generator catches up against elapsed time. | Measure offered and received rates, then validate the ingress model at n=7 and n=13 with the existing bars. |
| Medium | `m1_clients.rs:88–154` / PS1 | Zero blocks cannot establish zero receives. | CW `network.rs:526,880–904` independently requires mutual tracking and a link. Only the control installs links. It submits identical junk, but one block per member cannot prove every channel arrived. The planned signed vote is absent. | Install identical links in both arms, vary only tracking, and assert per-channel receives before blocking. |
| Medium | `m1_clients.rs:184–242` / C1, T6 | The test can pass with zero flood deliveries or with blocking disabled. | CW send feedback counts attempts. Frames fit the transport maximum and cadence is below every quota, so T6 throttling is untested. The consensus burst takes at least 3.27 s to serialize. Forty proofs are plausible because the honest client has a separate uplink and sends at 4/s. | Assert per-channel delivery and blocking, and exercise quota refusal separately. |
| Medium | `m1_client_payments.rs:124–158` / T1, BP2 | The test never establishes `NoKeys` or pool coexistence. | CW preserves per-link order, but a proposal can snapshot between admissions. A missing original also passes the cleanup assertion. The balance delta identifies the winner in this fixture. | Observe early rejection and gate proposals until both candidates are pooled. |
| Medium | `m1_client_payments.rs:167–225` / P1–P5, Y6 | An idle success path can pass with proof guards broken. | A 5 ms poll does not identify the receipt height. Bytes `1..33` correctly hold `tx_id`. The test accepts any matching finalization and never requires `busy`. | Locate the receipt by ID under load and exercise a tip without marshal evidence. |

The checks and report are pure moves. Even idle coded runs can shift at a fixed seed because CW network creation consumes the executor’s shared RNG.

**Missing tests**

- Per-channel PS1 delivery control and C1/T6 receive, block, and quota assertions.
- Both same-nonce candidates pooled before proposal.
- Loaded proof round trip with a known Y6 `busy` case.