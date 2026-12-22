# M2 PR 1a: Codex findings and responses

Round 1 of 2. Output: `m2-pr1a-codex-r1-output.md`. Verdict: approve with fixes, 1 High.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | DNS was resolved once, synchronously, at start: one bad name stopped every validator; an address change needed a restart. | Yes. | **Fixed, Commonware first:** a name is carried to CW as `Ingress::Dns` (CW `types.rs` `Ingress::resolve`, per dial, under the dialer's timeout); Kestrel's `resolve` and its 8-address cap are deleted. `Peers::primary` holds CW `Address`es. Live: four nodes at `localhost:*` met and a send finalized. Rules: one deleted (Kestrel's resolution), none added. |
| 2 | Medium | `--node i` failed when another node's name did not resolve. | Yes. | **Fixed by #1:** nothing is resolved before dialing. |
| 3 | Medium | Mixed devnets: per-node bind, devnet-wide IP bypass. | Yes. | **Fixed:** one decision, `Devnet::public()`, drives both: every node of a public devnet binds `0.0.0.0` with the check off. |
| 4 | Medium | `127.0.0.2` passed but nodes listen on `127.0.0.1`. | Yes. | **Fixed:** the only loopback literal is `127.0.0.1`. |
| 5 | Medium | Case variants of one name evaded the port-overlap check. | Yes. | **Fixed:** init lower-cases names; `devnet.json` accepts only lower-case names (checked live: `LOCALHOST:40001` beside `localhost:40000` is refused). |
| 6 | Low | Invalid DNS labels passed. | Yes. | **Fixed:** CW's `Hostname` validates names (`a..b`, `a-.example` refused). |

## Round 2 of 2 (the budget)

Output: `m2-pr1a-codex-r2-output.md`. Verdict: reject, 1 High in round 1's area (DNS): a **process-rule-3 stop**.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | Per-dial DNS through CW leaves resolution unbounded: CW's tokio resolver collects every answer (`tokio/runtime.rs`), the dialer collects candidates again, and a lookup dropped on timeout keeps running in tokio's blocking pool (network input rule). | Yes (pinned CW and tokio). | **Simpler design applied, for the owner:** hosts are IPv4 addresses only; DNS names are refused at init and load; nothing is resolved. This deletes the name path (CW `Hostname`, `Ingress::Dns`, Kestrel's lower-casing) and adds no mechanism. Names need either a bounded resolver (a CW patch or a Kestrel resolver: new mechanism) or acceptance of the gap: **owner's decision**. |
| 2 | Medium | AAAA answers could be dialed while nodes listen on IPv4. | Yes. | **Gone with #1** (no names). |
| 3 | Medium | A hosted `devnet.json` entry could have its ingress anywhere. | Yes. | **Fixed:** a node with a host has its ingress at its port + 1, checked at load. |

No further round (budget used).
