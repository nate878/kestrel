# 0039: transaction admission (M1 PR 4)

Date: 2026-12-14
Status: accepted (owner, 2026-12-14, with the M1 PR 4 plan, #77)

## Context
Network T2–T5 bound what a validator does with submitted transactions. Three points needed a decision before code:
- which keys a signature is checked against before the sender's first send is committed;
- which blocks a `recent` may name at admission;
- where a copy of an already-verified transaction is stopped.

## Decision
- **D-1: no keys, no admission.** T2 drops a transaction whose sender has no balance leaf, or that has neither a stored key record nor its own supplied keys. A new account's second payment is admitted only once its first send, which stores its keys, is committed. So the load client (PR 7, PR 9), and later the wallet, send a new account's payments one at a time until its keys are committed (owner, 2026-12-14).
- **D-2: a `recent` the validator knows is a committed block in the store's index** of the last 12,000 heights (decision 0038). It is in its window if a block on the published tip could still include it: `in_window(tip.timestamp_ms + 50, recent.timestamp_ms)`. The index gains a digest → height map, with the same owner and lifetime as its links.
- **D-3: the verified-ID check runs at T2,** before the verification queue. A transaction whose ID is in the verified-ID cache is dropped there. That is how T4's "a copy with other signature bytes neither evicts nor replaces the original" is kept cheaply.

## Alternatives considered
- Checking a later transaction under the keys of the sender's pooled first send: a new mechanism, since one pool entry depends on another and must leave when that one is evicted.
- Accepting cached unfinalized blocks as `recent`: the verdict would then change with certification and eviction.
- Stopping copies only in the pool: each copy would cost a signature check first.

## Consequences
- **New accounts:** their payments are sequential until their keys are committed, about one finality.
- **Admission reads only committed state:** the published tip and the index. It never depends on certification in progress.
- **One rule leaves for two:** T5's "a finalized block includes it" and "its sender's nonce passes it" are one rule in code, since an included transaction always passes its sender's nonce.
