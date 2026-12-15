//! Requesting over the sync channel (decision 0053, D-1): Commonware's p2p resolver picks the
//! peer, times the request out and retries it; this routes each reply to the request that asked
//! for its key, and that request's verdict back to the resolver. A refused reply blocks its
//! peer and the key is asked of another (CW `resolver/src/p2p/mod.rs`, module docs).

use super::key::Key;
use bytes::Bytes;
use commonware_resolver::{
    Consumer, Delivery, Fetch as Fetched, Outcome, Resolution, Resolver as _, p2p::Mailbox,
};
use commonware_utils::channel::{mpsc, oneshot};
use commonware_utils::sync::Mutex;
use core::sync::atomic::{AtomicU64, Ordering};
use kestrel_consensus::key::ValidatorKey;
use std::collections::BTreeMap;
use std::sync::Arc;

/// Each waiting request: its CW subscriber identity and where its replies go.
type Waiting = Arc<Mutex<BTreeMap<Key, (u64, mpsc::Sender<Reply>)>>>;

/// A peer's reply to a request, to be judged by the requester. Dropped unjudged, the key is
/// asked again without crediting or blaming the peer (`Unresolved`).
pub struct Reply {
    pub value: Bytes,
    verdict: Option<oneshot::Sender<Outcome>>,
    /// The request's route, closed on acceptance: CW retires its subscriber then.
    route: (Waiting, Key, u64),
}

impl Reply {
    /// The reply is valid: the request is complete and its peer credited. Its route closes, so
    /// the request's `next()` ends and the key may be asked again.
    pub fn accept(mut self) {
        let (waiting, key, id) = &self.route;
        let mut waiting = waiting.lock();
        if waiting.get(key).is_some_and(|(held, _)| held == id) {
            waiting.remove(key);
        }
        drop(waiting);
        self.judge(Outcome::Resolved(Resolution::Complete));
    }

    /// The reply is refused: its peer is blocked and the key asked of another. Never
    /// corruption (Y1–Y3).
    pub fn refuse(mut self) {
        self.judge(Outcome::Invalid);
    }

    fn judge(&mut self, outcome: Outcome) {
        if let Some(verdict) = self.verdict.take() {
            let _ = verdict.send(outcome);
        }
    }
}

impl Drop for Reply {
    fn drop(&mut self) {
        self.judge(Outcome::Unresolved);
    }
}

/// The resolver's consumer: hands each delivery to the request waiting for its key, if that
/// request is among the delivery's subscribers. Otherwise the verdict is dropped, which retires
/// only the delivered (stale) subscribers without judging the peer (CW `resolver/src/lib.rs`,
/// `Consumer::deliver`). A request still holding an earlier reply gets this one retried
/// (`Unresolved`: no credit or penalty).
#[derive(Clone, Default)]
pub struct Routes(Waiting);

impl Routes {
    /// The resolver has stopped: every waiting request's `next` ends with `None`.
    pub(super) fn close(&self) {
        self.0.lock().clear();
    }
}

impl Consumer for Routes {
    type Key = Key;
    type Value = Bytes;
    type Subscriber = u64;
    type Outcome = Outcome;

    fn deliver(
        &mut self,
        delivery: Delivery<Key, u64>,
        value: Bytes,
    ) -> oneshot::Receiver<Outcome> {
        let (verdict, outcome) = oneshot::channel();
        let (id, waiting) = match self.0.lock().get(&delivery.key) {
            Some((id, sender)) if delivery.subscribers.iter().any(|(s, _)| s == id) => {
                (*id, sender.clone())
            }
            _ => return outcome,
        };
        let reply = Reply {
            value,
            verdict: Some(verdict),
            route: (self.0.clone(), delivery.key, id),
        };
        match waiting.try_send(reply) {
            Ok(()) => {}
            // Dropping the reply asks again (`Unresolved`).
            Err(mpsc::error::TrySendError::Full(_)) => {}
            // The request is going: its drop cancels the fetch.
            Err(mpsc::error::TrySendError::Closed(mut reply)) => reply.verdict = None,
        }
        outcome
    }
}

/// The node's requests on the sync channel.
#[derive(Clone)]
pub struct Fetch {
    mailbox: Mailbox<Key, ValidatorKey, u64>,
    waiting: Waiting,
    ids: Arc<AtomicU64>,
}

impl Fetch {
    pub(super) fn new(mailbox: Mailbox<Key, ValidatorKey, u64>, routes: &Routes) -> Self {
        Self {
            mailbox,
            waiting: routes.0.clone(),
            ids: Arc::default(),
        }
    }

    /// Asks the network for `key` until a reply is accepted or the request is dropped. `None`
    /// while another request for the same key waits (one request per key at a time), or once
    /// the resolver has stopped.
    pub fn request(&self, key: Key) -> Option<Request> {
        let (sender, replies) = mpsc::channel(1);
        let id = self.ids.fetch_add(1, Ordering::Relaxed);
        {
            let mut waiting = self.waiting.lock();
            if waiting.contains_key(&key) {
                return None;
            }
            waiting.insert(key.clone(), (id, sender));
        }
        let request = Request {
            key: key.clone(),
            id,
            replies,
            fetch: self.clone(),
        };
        let fetched = Fetched {
            key,
            subscriber: id,
            span: tracing::Span::none(),
        };
        self.mailbox
            .clone()
            .fetch(fetched)
            .accepted()
            .then_some(request)
    }
}

/// One key asked of the network. Dropping it cancels the fetch.
pub struct Request {
    key: Key,
    id: u64,
    replies: mpsc::Receiver<Reply>,
    fetch: Fetch,
}

impl Request {
    /// The next peer's reply. After a refusal the resolver asks another peer, and its reply
    /// comes here. It waits until some peer replies (decision 0053, D-1); `None` once the
    /// resolver has stopped.
    pub async fn next(&mut self) -> Option<Reply> {
        self.replies.recv().await
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        let mut waiting = self.fetch.waiting.lock();
        if waiting.get(&self.key).is_some_and(|(id, _)| *id == self.id) {
            waiting.remove(&self.key);
        }
        drop(waiting);
        // Only this request's subscriber: a later request for the key keeps its own.
        let id = self.id;
        let _ = self.fetch.mailbox.clone().retain(move |_, s| *s != id);
    }
}

#[cfg(test)]
#[path = "fetch_tests.rs"]
mod tests;
