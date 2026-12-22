# M2 PR 1b: Codex findings and responses

Round 1 of 2. Output: `m2-pr1b-codex-r1-output.md`. Verdict: reject, 1 High.

| # | Severity | Finding | Verified? | Response |
|---|---|---|---|---|
| 1 | High | A failed attempt could leave live leases: the 15 s timeout dropped the future holding them, and an early return skipped cleanup. | Yes. | **Fixed:** no outer timeout. Each request is timed alone. Each lease enters the caller's list as soon as it exists, and is checked after. The attempt starts no request it could not also clean up within 15 s. **Rule added:** a lease whose removal fails, or whose request went unanswered (UPnP adds are held only once confirmed, so another holder's port is never removed), expires with its 30-minute lifetime. Bounded, and no ownership reconciliation. |
| 2 | Medium | PCP silence skipped NAT-PMP, and the protocol was chosen per port. | Yes (`crab_nat` `lib.rs` 220–241). | **Fixed:** the explicit `pcp::port_mapping` and `natpmp::port_mapping` APIs, each for both ports, with cleanup between protocols. Test: PCP silent, then NAT-PMP. |
| 3 | Medium | UPnP SOAP calls could wait 10 s each. | Yes. | **Fixed:** every UPnP call is under the 2 s per-request timer. |
| 4 | Medium | Renewal: UPnP used the WAN IP as the internal client; a renewed port was not checked; the 60 s floor let short leases lapse. | Yes. | **Fixed:** the lease keeps its LAN endpoint. Every renewal is checked for port and lifetime. A grant under 2 minutes fails, so the half-life is at least a minute without any floor. Test: a renewal that moves the port. |
| 5 | Medium | Holder: signals registered late; the signal exit was 0; a fatal stop waited on mapping work. | Yes. | **Fixed:** signals are registered before anything is mapped. A signal removes the leases, then exits 1, reporting what could not be removed. On a node's own stop nothing more runs (the leases expire): **rule deleted**, "removed on a clean stop". |
| 6 | Medium | `node check`'s bind test was racy and mislabelled errors; the holder mapped before the node ran. | Yes. | **Fixed:** the check holds both listeners for its whole run, so a node starting then fails visibly. `AddrInUse` is told apart from other errors. The holder maps from the node's first height report, after its networks are up. |
| 7 | Medium | Probe threads uncapped; `scope.spawn` panics. hyper's `tokio::spawn`. | Yes. | **Fixed:** 8 at a time, `Builder::spawn_scoped` with the error reported. **Not changed, for the owner:** `igd-next`'s hyper drives its HTTP connection with `tokio::spawn` inside the dependency (Kestrel's own code spawns through CW). |
| 8 | Medium | Diagnostics: no probes on loopback; one line for both ports; non-global addresses could read as public. | Yes. | **Fixed:** probes always run. There is one line per port. "Public" is CW's `is_global` minus CGNAT. "Reachable from the internet" stays (the owner's wording, plan P-7), with a note that the other machine's check is the proof. |
| — | — | Mixed devnet: gated on the whole devnet, not the node's own host. | Yes. | **Fixed:** the gate is the node's own host. |

## Round 2 of 2 (the budget): process-rule-3 stop

Output: `m2-pr1b-codex-r2-output.md`. Verdict: reject. Its High is in round 1's area again (lease ownership), so this is a **process-rule-3 stop**. Nothing more was patched.

- **High:** UPnP `AddPortMapping` can succeed by updating an existing forward (UPnP WANIPConnection §2.4.16). `node check`, or the node on a signal, then deletes a forward the person made by hand. **Verified:** yes.
- **Mediums (verified, not patched):**
  - failed rollbacks are hidden when a later protocol succeeds;
  - SSDP sends three searches at once, and macOS's `route` runs outside the budget;
  - the probe threads and hyper's `tokio::spawn` bypass CW;
  - a rejected renewal sets the retry timer;
  - a signal waits out the operation in progress, and losing one Unix registration drops both;
  - `node check` releases its ports before the probes, and a failed cleanup still exits 0;
  - CW's `is_global` accepts multicast, only the first lease is classified, and a failed pair gets one line.

**Why the standing rule does not apply:** the simpler designs either keep UPnP and add an ownership check (no CW mechanism, and it adds code) or drop UPnP, against the owner's direction. Either way, **for the owner**:
- **(A) Keep UPnP, never touch a forward Kestrel did not create.** Before each UPnP add, `GetSpecificPortMappingEntry` on that port:
  - an existing entry to this computer is used, never renewed or removed;
  - an entry to another device fails;
  - PCP and NAT-PMP keep their per-client mappings.

  `node check` maps nothing. It asks the gateway for its external address (classification: public, CGNAT or double NAT) and runs the peer probes; the running node's log line is the mapping report. This deletes the check's map/remove path and adds one request per port.
- **(B) Drop UPnP: PCP and NAT-PMP only.** This deletes `igd-next`, its hyper stack (about 25 crates, 9 vet exemptions in all) and the `tokio::spawn` gap. Routers without PCP or NAT-PMP get the manual forwarding instructions. Many ISP routers speak only UPnP.
- **(C) No automatic mapping.** `node check` says what to forward by hand. This deletes everything here.

Recommended: (A). It keeps your direction (UPnP fallback), and every remaining Medium is in code that (A) rewrites or deletes.

## Owner ruling: option A (2026-12-16; decision 0054)

Built on this branch:
- **The High:** UPnP reads the router's table first (`GetGenericPortMappingEntry`, at most 16 entries, inside the attempt's deadline; a longer or unreadable table means UPnP isn't used). `owner` decides:
  - a forward of the port to another device fails;
  - someone else's forward to this computer is used and never renewed or removed (`Inner::Manual`);
  - Kestrel's own forward (description `kestrel devnet`) is renewed.

  Test: `upnp_leaves_others_forwards_alone`.
- **`node check` maps nothing:** `portmap::external` asks the router's public address (NAT-PMP, then UPnP). This deletes the check's map/remove path, its port holding and its per-port lines.
- **Round 2's Mediums:**
  - A failed cleanup stops the fallback.
  - A rejected renewal keeps the last accepted lifetime (tested).
  - Whichever signal registered is kept.
  - Multicast is not public (tested).
  - macOS's `route` is waited for at most 2 s, its output capped.
- **Not changed (stated):**
  - SSDP's three search datagrams, inside igd-next, bounded by its 2 s search.
  - hyper's internal `tokio::spawn` (the dependency's, not Kestrel's).
  - Probes on at most 8 OS threads, not runtime tasks.
- **Live (network namespace, no gateway):** `node check` gives the router line and six `✔` peer lines, exit 1, in 3.8 s. Node 0 logged its failed mapping once and exited on SIGTERM.

No further Codex round (budget used).
