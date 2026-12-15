//! Y1 over the resolver (decision 0053, D-1): the state sync's CW source. Each request is a
//! `Key::State` fetch. A reply that does not decode is refused at once; the first that does is
//! handed to CW's sync engine with feedback, and the engine's verdict goes back to the resolver:
//! accepted credits the peer, rejected blocks it and the key is asked of another, whose reply is
//! the next candidate. Each accepted reply is progress (D-1, D-9). Tests: `engine_sync_tests.rs`,
//! which runs a serving engine.

use super::fetch::{Fetch, Reply, Request as Asked};
use super::key::Key;
pub use super::progress::Progress;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::qmdb::sync::{Feedback, Request, Response, Source, source};
use commonware_utils::channel::{mpsc, oneshot};
use futures::future::{Either, select};
use kestrel_execution::state::{Family, Op, read_response};

type Served = Response<Family, Op, Digest>;

/// Why the resolver gave no reply.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Unanswered {
    /// The key is already asked, or the resolver's mailbox refused the fetch.
    Busy,
    /// The resolver has stopped.
    Stopped,
}

impl core::fmt::Display for Unanswered {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        match self {
            Self::Busy => f.write_str("the resolver did not take the state request"),
            Self::Stopped => f.write_str("the resolver stopped"),
        }
    }
}

impl std::error::Error for Unanswered {}

/// The state sync's source over the node's resolver.
pub struct StateSource<E> {
    context: E,
    fetch: Fetch,
    progress: Progress,
}

impl<E> StateSource<E> {
    pub fn new(context: E, fetch: Fetch, progress: Progress) -> Self {
        Self {
            context,
            fetch,
            progress,
        }
    }
}

impl<E> Source for StateSource<E>
where
    E: Clock + Spawner + Supervisor + Send + Sync,
{
    type Family = Family;
    type Digest = Digest;
    type Op = Op;
    type Error = Unanswered;

    async fn serve(&self, request: Request<Family>) -> source::Result<Self> {
        let mut asked = self
            .fetch
            .request(Key::State(request))
            .ok_or(Unanswered::Busy)?;
        let (response, reply) = decoded(&mut asked, &request)
            .await
            .ok_or(Unanswered::Stopped)?;
        let (verdict, judged) = oneshot::channel();
        let (candidates, next) = mpsc::channel(1);
        let progress = self.progress.clone();
        let size = counted(&response, &reply);
        self.context.child("relay").spawn(move |context| {
            relay(
                context,
                Relay {
                    asked,
                    request,
                    reply,
                    size,
                    judged,
                    candidates,
                    progress,
                },
            )
        });
        Ok((response, Some(Feedback::new(verdict, next))))
    }
}

/// The next reply that decodes; each that does not is refused, blocking its peer. `None` once
/// the resolver has stopped.
async fn decoded(asked: &mut Asked, request: &Request<Family>) -> Option<(Served, Reply)> {
    loop {
        let reply = asked.next().await?;
        match read_response(request, reply.value.clone()) {
            Some(response) => return Some((response, reply)),
            None => reply.refuse(),
        }
    }
}

/// The operations and bytes a reply carried.
fn counted(response: &Served, reply: &Reply) -> (u64, u64) {
    let operations = match response {
        Response::Operations { operations, .. } => operations.len() as u64,
        Response::Boundary { .. } => 1,
    };
    (operations, reply.value.len() as u64)
}

/// One request's candidate under judgement, and where the next ones go.
struct Relay {
    asked: Asked,
    request: Request<Family>,
    reply: Reply,
    size: (u64, u64),
    judged: oneshot::Receiver<bool>,
    candidates: mpsc::Sender<(Served, oneshot::Sender<bool>)>,
    progress: Progress,
}

/// Carries CW's verdicts to the resolver until a candidate is accepted. Dropped feedback leaves
/// the reply unjudged (`Unresolved`) and cancels the request, as CW's `Feedback` says.
async fn relay<E: Clock>(context: E, mut relay: Relay) {
    loop {
        match relay.judged.await {
            Ok(true) => {
                let (operations, bytes) = relay.size;
                relay.progress.state(context.current(), operations, bytes);
                relay.reply.accept();
                return;
            }
            Ok(false) => relay.reply.refuse(),
            Err(_) => return,
        }
        let next = {
            let waiting = core::pin::pin!(decoded(&mut relay.asked, &relay.request));
            let closed = core::pin::pin!(relay.candidates.closed());
            match select(waiting, closed).await {
                Either::Left((Some(next), _)) => next,
                Either::Left((None, _)) | Either::Right(_) => return,
            }
        };
        let (response, reply) = next;
        let (verdict, judged) = oneshot::channel();
        relay.size = counted(&response, &reply);
        if relay.candidates.send((response, verdict)).await.is_err() {
            return;
        }
        relay.reply = reply;
        relay.judged = judged;
    }
}
