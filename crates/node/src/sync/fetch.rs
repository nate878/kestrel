//! Requesting over the sync channel (decision 0053, D-1): Commonware's p2p resolver picks the
//! peer, times the request out and retries it; this routes each reply to the request that asked
//! for its key, and that request's verdict back to the resolver. A refused reply blocks its
//! peer and the key is asked of another (CW `resolver/src/p2p/mod.rs`, module docs).

use super::key::Key;
use bytes::Bytes;
use commonware_resolver::{Consumer, Delivery, Resolver as _, p2p::Mailbox};
use commonware_utils::channel::{mpsc, oneshot};
use commonware_utils::sync::Mutex;
use kestrel_consensus::key::ValidatorKey;
use std::collections::BTreeMap;
use std::sync::Arc;

type Waiting = Arc<Mutex<BTreeMap<Key, mpsc::Sender<Reply>>>>;

/// A peer's reply to a request, to be judged by the requester.
pub struct Reply {
    pub value: Bytes,
    verdict: oneshot::Sender<bool>,
}

impl Reply {
    /// The reply is valid: the request is complete and its peer credited.
    pub fn accept(self) {
        let _ = self.verdict.send(true);
    }

    /// The reply is refused: its peer is blocked and the key asked of another. Never
    /// corruption (Y1–Y3).
    pub fn refuse(self) {
        let _ = self.verdict.send(false);
    }
}

/// The resolver's consumer: hands each delivery to the request waiting for its key. With none
/// waiting, the verdict is dropped, which retires the key without judging its peer.
#[derive(Clone, Default)]
pub struct Routes(Waiting);

impl Consumer for Routes {
    type Key = Key;
    type Value = Bytes;
    type Subscriber = ();
    type Outcome = bool;

    fn deliver(&mut self, delivery: Delivery<Key, ()>, value: Bytes) -> oneshot::Receiver<bool> {
        let (verdict, outcome) = oneshot::channel();
        if let Some(waiting) = self.0.lock().get(&delivery.key) {
            let _ = waiting.try_send(Reply { value, verdict });
        }
        outcome
    }
}

/// The node's requests on the sync channel.
#[derive(Clone)]
pub struct Fetch {
    mailbox: Mailbox<Key, ValidatorKey>,
    waiting: Waiting,
}

impl Fetch {
    pub(super) fn new(mailbox: Mailbox<Key, ValidatorKey>, routes: &Routes) -> Self {
        Self {
            mailbox,
            waiting: routes.0.clone(),
        }
    }

    /// Asks the network for `key` until a reply is accepted or the request is dropped. `None`
    /// while another request for the same key waits: one request per key at a time.
    pub fn request(&self, key: Key) -> Option<Request> {
        let (sender, replies) = mpsc::channel(1);
        {
            let mut waiting = self.waiting.lock();
            if waiting.contains_key(&key) {
                return None;
            }
            waiting.insert(key.clone(), sender);
        }
        let mut mailbox = self.mailbox.clone();
        let _ = mailbox.fetch(key.clone());
        Some(Request {
            key,
            replies,
            fetch: self.clone(),
        })
    }
}

/// One key asked of the network. Dropping it cancels the fetch.
pub struct Request {
    key: Key,
    replies: mpsc::Receiver<Reply>,
    fetch: Fetch,
}

impl Request {
    /// The next peer's reply. After a refusal the resolver asks another peer, and its reply
    /// comes here; `None` once the resolver has stopped.
    pub async fn next(&mut self) -> Option<Reply> {
        self.replies.recv().await
    }
}

impl Drop for Request {
    fn drop(&mut self) {
        self.fetch.waiting.lock().remove(&self.key);
        let key = self.key.clone();
        let _ = self.fetch.mailbox.clone().retain(move |k, _| k != &key);
    }
}
