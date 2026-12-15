You are reviewing one change to Kestrel. Kestrel is a small post-quantum proof-of-stake payments chain in Rust, built on Commonware (pinned at `2a4fd93`, v2026.11.0; vendored consensus in `vendor/commonware-consensus`; other crates in `~/.cargo/registry/src/*/commonware-*-2026.11.0`). The project rules are in `CLAUDE.md`; treat its hard rules as fixed. You have read-only access to the repository at the checked-out commit.

**Mode:** diff, round 2 of at most 3 (safety code: network input and storage reads). M1 PR 8a, serving state sync: plan `docs/superpowers/plans/2026-12-15-m1-pr8-state-sync.md` Tasks 1–3; decision `docs/decisions/0053-m1-pr8-state-sync.md` (D-1 to D-7 approved by the owner).

**What it does:**
- `crates/node/src/sync/key.rs`: the sync channel's CW resolver key `Key` (`Offer`, `State(qmdb Request)`, `Pins(b)`, `Blocks { top, count }`) and the replies `Tip`, `Pins`, `Blocks`, in CW's codec. `VALUE_MAX` is the frame less the resolver's response framing.
- `crates/execution/src/state/sync.rs`: `FETCH_BATCH` 1,024 → 129, the largest n whose `max_response_size(n, OP_MAX)` fits (D-3); two S4 resume tests scale their interruption.
- `crates/node/src/sync/serve.rs`: `Serving`, the resolver's `Producer`. At most `SERVES_MAX` = 4 serves at once (D-2); no reply (CW's error reply) before `publish`, beyond the bound, or for what the member does not hold; a local store error stops the node through `publish`'s receiver.
- `crates/node/src/sync/fetch.rs`: `Routes`, the resolver's `Consumer`, hands each delivery to the `Request` waiting for its key; `Reply::accept`/`refuse` is the verdict (CW `Outcome`), a reply dropped unjudged is `Unresolved`, a key nobody waits for is `Ignored`. 8b builds the syncing start on it.
- `crates/node/src/sync/mod.rs`: `sync::start` runs the resolver on the sync channel under C1's frame limit; `engine.rs` publishes the store and marshal's finalizations to it and adds its halt to the engine's stops; `sim/src/coded/node.rs` starts it per member before `start::start`.
- Specs: network C3, T6 and the sync row; storage Y3, Y6 and Limits.

**Round 1** (`prompts/reviews/m1-pr8a-codex-r1-output.md`) found one High and three Medium; the answers and fixes are in `prompts/reviews/m1-pr8a-codex-findings.md`. Check first that each fix is right and complete: `not_held` (is any error a peer's state request can cause on a sound database missing from it, so a peer could stop the node? is any local corruption in it?), the subscriber identities and dropped verdicts in `fetch.rs`, the watcher that closes the routes, and the blocks reply's floor and tip checks. Then the checks below, without repeating settled round-1 points.

**Review** `git diff origin/docs/m1-pr8-plan...HEAD`, with `docs/spec/network.md` (C1–C3, T6), `docs/spec/storage.md` (Y1–Y6, Limits) and decision 0053.

## Check

1. **Network input stays bounded and never stops the node.** Can any peer-chosen key (any `Request` size/start/max_ops, any `b`, any `top`/`count`) make a serve return a store error that `answer` maps to a stop, panic, or allocate beyond one reply? Check `History::pins`, `Store::retained`, QMDB's `serve`, and the `b >= leaves` fence. Is everything a peer can make the server hold bounded (CW engine's `serves` pool vs `SERVES_MAX`, spawned tasks, the `Permit` on every path)?
2. **Corruption stops the node.** Is a real local read error ever mapped to "no reply" instead of a stop (hard rule)? Is the archive missing the tip `Stop::Corrupt`?
3. **The frame bound (D-3):** is every reply surely ≤ `VALUE_MAX` and every request ≤ `SYNC_REQUEST_MAX`? Is `largest_sync_reply_fits_the_channel` right about CW's bound and the resolver's framing (`resolver/src/p2p/wire.rs`)? Does `FETCH_BATCH` = 129 change Y1's window caps (`BUFFERED_OPS_MAX`) or any other invariant?
4. **Consistency:** is the offer's header, offer and range read together under one lock (Y6.1)? Is releasing the lock before marshal's lookup safe?
5. **The consumer (`Routes`, `Fetch`, `Request`):** CW's `Consumer::deliver` contract (`resolver/src/lib.rs`): dropping the verdict sender, `retain` on drop, a retry delivered while the previous verdict is in flight (`try_send` on a channel of 1), two requests for one key. Can a reply be lost so a request waits forever, or a key retire while someone waits?
6. **Wiring:** does the engine's new `sync_serving` future, or the sim's added channel (metered, gated, retransmitted like the others), change any existing behaviour or stop condition?
7. Do the tests prove their spec lines (`sync_serving_bounded`, `offer_needs_the_tips_finalization`, `blocks_reply_cut_to_fit`, `no_store_no_reply`, `engine_serves_sync`, `sync_keys_round_trip`, `routes_hand_each_reply_to_its_request`)?

## Rules

- Verify against the repository files and the pinned Commonware source. Do not guess.
- Mark anything you cannot verify as "unverified".
- Do not reopen settled decisions (0040–0052, and 0053's D-1 to D-7) unless they break a hard rule.

## Output

Keep it under about 500 words.

1. Verdict: approve, approve with fixes, or reject.
2. A findings table: severity (High, Medium, Low) | file:line or rule | issue | evidence | smallest fix.
3. Missing tests: one line each.
