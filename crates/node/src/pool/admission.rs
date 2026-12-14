//! T2 and T3: a submitted transaction is checked against the published tip's state before any
//! signature check, then waits in the fair verification queue. Leaving the queue under the
//! budget, it is checked again, then its signature (`ledger::execute::authorize`, the one
//! check block execution also uses); a valid one enters the verified-ID cache and the pool.

use super::{
    CACHE_ENTRIES, CACHE_TTL, CHECK_BURST, CHECKS_PER_SECOND, Expiring, Inserted, NONCE_AHEAD,
    PER_SENDER, Pool, queue::Queue,
};
use commonware_cryptography::{Hasher as _, Sha256};
use commonware_parallel::Strategy;
use commonware_runtime::{Clock, Quota, RateLimiter, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::NZU32;
use kestrel_crypto::address::Address;
use kestrel_execution::{
    ledger::{
        execute::{Params, Reason, View, authorize},
        records::Account,
        validity::{SPACING_MS, in_window},
    },
    store::{Error, Store},
};
use kestrel_protocol::tx::Transaction;
use std::{collections::BTreeMap, sync::Arc};

/// Why a transaction was dropped before its signature check: one variant per T2 and T3 item.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Dropped {
    Decode,
    ChainId,
    /// Its exact bytes are in the envelope cache.
    Envelope,
    /// Its ID is in the verified-ID cache, or the pool holds it (decision 0039, D-3).
    Verified,
    /// Its `recent` is not a committed block in the index, or no block on the tip can name it
    /// (decision 0039, D-2).
    Recent,
    /// Its sender has no balance leaf.
    NoSender,
    /// Its sender has no stored keys and it supplies none (decision 0039, D-1).
    NoKeys,
    /// Its nonce is outside [account nonce, account nonce + 64).
    Nonce,
    /// Its sender already has 64 in the pool and the queue.
    SenderFull,
    QueueFull,
    PeerFull,
}

/// What became of a transaction that left the queue.
#[derive(Debug, PartialEq, Eq)]
pub enum Checked {
    /// Its signature verified; this is what the pool did with it.
    Pooled(Inserted),
    /// Its signature, or its keys, failed (V4, V5).
    Refused(Reason),
    /// The published tip moved and a T2 item now drops it, with no signature check.
    Stale(Dropped),
}

type Id = [u8; 32];

pub struct Admission<E: Clock + Supervisor, P: Ord + Clone> {
    context: E,
    params: Params,
    limiter: RateLimiter<E>,
    envelopes: Expiring<Id>,
    verified: Expiring<Id>,
    queue: Queue<P>,
    pool: Pool,
}

impl<E: Clock + Supervisor, P: Ord + Clone> Admission<E, P> {
    /// Admission for the chain with these `params`, timed by `context`'s clock.
    pub fn new(context: E, params: Params) -> Self {
        // A burst of 2: the runtime's timer wakes a waiting verifier once a millisecond, when two
        // checks are due, and no second holds more than 2,000 plus the burst (Codex 4b round 1).
        let quota = Quota::per_second(NZU32!(CHECKS_PER_SECOND)).allow_burst(NZU32!(CHECK_BURST));
        Self {
            limiter: RateLimiter::direct_with_clock(quota, context.child("budget")),
            context,
            params,
            envelopes: Expiring::new(CACHE_ENTRIES, CACHE_TTL),
            verified: Expiring::new(CACHE_ENTRIES, CACHE_TTL),
            queue: Queue::new(),
            pool: Pool::new(),
        }
    }

    /// T2, then T3's caps, for `bytes` from `peer`, against `store`'s published tip. The
    /// envelope enters its cache only once the transaction is queued. The outer error is the
    /// store's (corruption stops the node).
    pub async fn receive<SE, T, S>(
        &mut self,
        peer: P,
        bytes: &[u8],
        store: &Store<SE, T, S>,
    ) -> Result<Result<(), Dropped>, Error>
    where
        SE: commonware_storage::Context + Spawner,
        T: OrderedTranslator,
        S: Strategy,
    {
        let Ok(tx) = Transaction::decode(bytes) else {
            return Ok(Err(Dropped::Decode));
        };
        if tx.chain_id != self.params.chain_id {
            return Ok(Err(Dropped::ChainId));
        }
        let now = self.context.current();
        let envelope = Sha256::hash(&[bytes]).0;
        if self.envelopes.contains(&envelope, now) {
            return Ok(Err(Dropped::Envelope));
        }
        if self.verified(&tx.id(), now) {
            return Ok(Err(Dropped::Verified));
        }
        if let Err(dropped) = state_checks(&tx, store).await? {
            return Ok(Err(dropped));
        }
        let sender = *tx.sender.hash();
        if self.pool.count_of(&sender) + self.queue.count_of(&sender) >= PER_SENDER {
            return Ok(Err(Dropped::SenderFull));
        }
        if let Err(dropped) = self.queue.push(peer, tx) {
            return Ok(Err(dropped));
        }
        self.envelopes.insert(envelope, now);
        Ok(Ok(()))
    }

    /// The next queued transaction, from the peer after the one served last, if the budget
    /// allows a check now: T2's state items again against the published tip, then its
    /// signature. A valid one enters the verified-ID cache and the pool. `None` when the queue
    /// is empty or this second's budget is spent.
    pub async fn verify_next<SE, T, S>(
        &mut self,
        store: &Store<SE, T, S>,
    ) -> Result<Option<(P, Id, Checked)>, Error>
    where
        SE: commonware_storage::Context + Spawner,
        T: OrderedTranslator,
        S: Strategy,
    {
        if self.queue.len() == 0 || self.limiter.check().is_err() {
            return Ok(None);
        }
        let Some((peer, tx)) = self.queue.pop() else {
            return Ok(None);
        };
        let id = tx.id();
        let now = self.context.current();
        if self.verified(&id, now) {
            return Ok(Some((peer, id, Checked::Stale(Dropped::Verified))));
        }
        let (recent_ms, account) = match state_checks(&tx, store).await? {
            Ok(found) => found,
            Err(dropped) => return Ok(Some((peer, id, Checked::Stale(dropped)))),
        };
        let checked = match authorize(&self.params, &account, &tx)? {
            Err(reason) => Checked::Refused(reason),
            Ok(()) => {
                self.verified.insert(id, now);
                Checked::Pooled(self.pool.insert(Arc::new(tx), recent_ms))
            }
        };
        Ok(Some((peer, id, checked)))
    }

    /// After a committed block whose transactions came from `senders`: each sender's pooled
    /// transactions below its new nonce leave, and so does every transaction whose `recent`
    /// no block on the new tip can name (T5). Returns the IDs that left.
    pub async fn committed<'a, SE, T, S>(
        &mut self,
        senders: impl IntoIterator<Item = &'a Address>,
        store: &Store<SE, T, S>,
    ) -> Result<Vec<Id>, Error>
    where
        SE: commonware_storage::Context + Spawner,
        T: OrderedTranslator,
        S: Strategy,
    {
        let view = View {
            state: store.state(),
            parent: None,
        };
        let mut nonces = BTreeMap::new();
        for sender in senders {
            if let Some(account) = view.account(sender).await? {
                nonces.insert(*sender.hash(), account.leaf.nonce);
            }
        }
        let tip_ms = store.published().tip().header.timestamp_ms;
        Ok(self.pool.committed(&nonces, tip_ms))
    }

    /// Whether `id` was verified: in the verified-ID cache, or still pooled after its cache
    /// entry expired (D-3).
    fn verified(&mut self, id: &Id, now: std::time::SystemTime) -> bool {
        self.verified.contains(id, now) || self.pool.contains(id)
    }

    /// The pool in arrival order, for `Store::build`.
    pub fn candidates(&self) -> Vec<Arc<Transaction>> {
        self.pool.candidates()
    }

    /// Transactions waiting for a signature check.
    pub fn queued(&self) -> usize {
        self.queue.len()
    }
}

/// T2's items that read the published tip's state: `tx`'s `recent` and its sender's records.
/// Gives the `recent` block's time and the sender's account.
async fn state_checks<SE, T, S>(
    tx: &Transaction,
    store: &Store<SE, T, S>,
) -> Result<Result<(u64, Account), Dropped>, Error>
where
    SE: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    let tip_ms = store.published().tip().header.timestamp_ms;
    let Some(recent_ms) = store.committed_recent(&tx.recent) else {
        return Ok(Err(Dropped::Recent));
    };
    // The earliest block on the tip (BV1) must still be able to name it (V2).
    let nameable = tip_ms
        .checked_add(SPACING_MS)
        .is_some_and(|earliest| in_window(earliest, recent_ms));
    if !nameable {
        return Ok(Err(Dropped::Recent));
    }
    let view = View {
        state: store.state(),
        parent: None,
    };
    let Some(account) = view.account(&tx.sender).await? else {
        return Ok(Err(Dropped::NoSender));
    };
    if account.keys.is_none() && tx.keys.is_none() {
        return Ok(Err(Dropped::NoKeys));
    }
    let nonce = account.leaf.nonce;
    if tx.nonce < nonce || tx.nonce >= nonce.saturating_add(NONCE_AHEAD) {
        return Ok(Err(Dropped::Nonce));
    }
    Ok(Ok((recent_ms, account)))
}
