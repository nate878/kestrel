# 0048: the sim drives the real node: its view of the engine, the members' storage and the load (M1 PR 6e)

Date: 2026-12-14
Status: accepted (decided by Claude on the owner's standing instructions, 2026-12-14; for the owner's review with PR 6e); its deadline miss amended by decision 0056 (owner, 2026-12-21)

## Context
6e switches the sim's coded runs from its stand-ins to `kestrel_node::start` and `engine` (plan Task 7; decisions 0041 D-2 and D-5, 0042, 0047). Four points were not fixed by the plan:
- **The checks need the engine's reports.** Every coded scenario's checks read what Simplex reports at each member: M3's finalized chain, D4, V4/V5 through CW's mock reporter, T9's view ends and T11's finality times. They also read marshal's deliveries (T11's delivery times, B4's order, G5's redelivery). `engine` builds its reporters itself, so the sim saw none of these.
- **Fixed partition names.** The signer record's `signer`, the voter's `voter-<chain>-0` and marshal's `marshal-*` are fixed. All members share one deterministic runtime's storage (STATUS, 6e handoff).
- **The charge per commit.** Decision 0042 charges 35 ms per committed delivery, cached or executed. 6b's hook charged only executed blocks.
- **The load and the deadline-miss count** needed exact definitions.

## Decision
- **The engine's tap** (`kestrel_node::tap`, under `test-utils` only, as D-2's charge).
  - `engine::Config::tap` is `Option<Tap>`: `Tap { activity, delivered }`.
  - `Reported` wraps Simplex's reporter, and `Delivered` wraps marshal's reporter (the application). Each calls its tap, then forwards the same activity and returns the inner reporter's answer.
  - In a release build the field is `Option<()>` and nothing is wrapped. CI's `release_has_no_test_utils` keeps the module out.
- **The charge reports each new commit.**
  - `Charge` takes `Work { executed, committed }`: the store's count of executed blocks, and the height a delivery newly committed.
  - It is called when either is present, so a delivery committed from the cache is charged too (decision 0042's 35 ms; the plan's 6e note).
  - Test: `charge_reports_each_new_commit`.
- **Each member's storage namespace** (`sim/src/coded/ns.rs`): the runtime's context with every partition name prefixed `m<i>-`.
  - It is built as CW's own test wrappers are (`commonware_runtime::mocks::ReadGateContext`).
  - It needs governor's clock trait, which CW's contexts implement, so `governor` 0.10.4 becomes a sim dev-dependency. It is already in the lock through `commonware-runtime`, at the same version.
  - Test: `members_storage_is_apart`.
- **Members start without a signer record** (`votes: false`) and hand the engine their key directly, as `engine_tests` does. The signer in the sim is 6g's.
- **The load** (`sim/src/load.rs`; D-5):
  - Accounts and rate:
    - 64 genesis-funded accounts, with spending keys derived from their index and no keys in state;
    - 300 transfers a second.
  - Sending rules:
    - an account without stored keys sends one transfer at a time, carrying its keys, until it commits (decision 0039, D-1);
    - an account with stored keys keeps up to 16 nonces in flight;
    - an account whose oldest transfer is 10 s uncommitted sends again from its committed nonce;
    - a slot that finds no account allowed to send is skipped.
  - Where transfers go: each transfer goes to every running member's `Admission::receive`. A per-member task runs `verify_next` under T3's budget, which is PR 7's channel's job.
  - `recent` names the lowest committed tip among running members; nonces come from the highest.
  - Signing is hedged, with randomness from the run's seed (`sign_hedged_for_test`), so runs stay reproducible.
  - T10's extra run that had every transfer carry its sender's keys cannot be built on the real chain: genesis admits at most 512 accounts (`ACCOUNTS_MAX`), and an account carries its keys only in its first send. It becomes "half first sends": the genesis accounts fund new accounts, and each new account, once funded, sends its first transfer, carrying its keys (for the owner's review).
- **What the sim records from a block.** A block is first seen when its leader's notarize vote leaves, which is the leader's proposal: its view, leader and time. It is filled in from the finalized block marshal delivers: its height, its transfers, and when each was submitted. The payment proxy runs from submission to delivery.
- **Decision 0042's deadline miss, as observed.** A member misses view v when it reported v's notarization and released no finalize vote for v.
  - CW's voter votes finalize only after certification succeeds. It nullifies instead at the certification timeout or on a refusal, and a cancelled certification sends neither.
  - Notarizations from the last 2 s of the run are not judged.
  - The restarted member's window opens at its kill, not its restart: a certification in flight when the member is killed can only end with it.
- **Members start together.** A member's start takes simulated time (its stores open, its channels register). `Coded::start_all` launches every member, then releases them at one instant, as a devnet's members start together. Started one after another, the last members missed the first view's shards. Member 5 of the idle T10 run then took about 11 s to vote again, though T5's member joining 30 s late finalizes within about 3 s. That observation is left for the owner (STATUS).
- **The votes burst** (decision 0047): the vote channel's tap compares each own vote's requested peers with those the rate limit passed, and counts the refused ones per peer. `coded_smoke` and T10's healthy runs assert none.
- **The sim's vote watcher** (`observer::Watched`) on a channel it does not judge now passes the inner sender's rate-limit refusal through unchanged. The engine takes one sender type for its five channels, so every channel carries the same wrappers, and only the vote channel's are read.

## Alternatives considered
- **Reconstructing finalizations from the network or the stores:** neither shows what each member's engine reported, which M3, T9 and T11 are defined on.
- **An extra reporter as a generic engine parameter:** a configuration option no release build uses.
- **Partition prefixes as node configuration:** a configuration option for the sim alone.
- **A signer record per member now:** 6g's scope; 6e runs the voters as `engine_tests` does.

## Consequences
- **Rules:** none added to the specs. Two `test-utils` hooks now exist in `kestrel-node` (D-2's charge, extended, and the tap). Both are absent from release builds.
- **The sim deletes its stand-ins:** the dummy block, application, executor, oracle and certifier.
- **Changed measurements.** The coded runs' figures are now the real node's, with real transfer sizes (2,662 bytes plain, 4,040 with keys) and the node's own block pace (BP1's 50 ms spacing, not the stand-in's 250 ms). The idle run's leaders build empty blocks at the view pace.
- **Revisit** the tap if PR 9's binary needs any of it as real metrics.
