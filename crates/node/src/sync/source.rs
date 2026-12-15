//! Y1 over the resolver (decision 0053, D-1): the state sync's CW source. Each request is a
//! `Key::State` fetch. A reply that does not decode is refused at once; the first that does is
//! handed to CW's sync engine with feedback, and the engine's verdict goes back to the resolver:
//! accepted credits the peer, rejected blocks it and the key is asked of another, whose reply is
//! the next candidate. Progress (D-1) counts accepted replies only. Tests: `engine_sync_tests.rs`,
//! which runs a serving engine.

use super::fetch::{Fetch, Reply, Request as Asked};
use super::key::Key;
use commonware_cryptography::sha256::Digest;
use commonware_runtime::telemetry::metrics::{Counter, Gauge, raw};
use commonware_runtime::{Clock, Metrics, Spawner, Supervisor};
use commonware_storage::qmdb::sync::{Feedback, Request, Response, Source, source};
use commonware_utils::channel::{mpsc, oneshot};
use commonware_utils::sync::Mutex;
use futures::future::{Either, select};
use kestrel_execution::state::{Family, Op, read_response};
use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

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

/// Sync progress (D-1): what accepted replies carried, and when the last one arrived, so an
/// operator sees a stalled sync. The peer count is CW's p2p `connected` metric.
#[derive(Clone)]
pub struct Progress {
    operations: Counter,
    bytes: Counter,
    last_valid_ms: Gauge,
    /// When the syncing start last saw a valid reply of any kind, or began (D-9).
    progressed: Arc<Mutex<SystemTime>>,
}

impl Progress {
    /// Registers the metrics under `context`'s label.
    pub fn new(context: &impl Metrics) -> Self {
        Self {
            operations: context.register(
                "operations",
                "state operations in accepted sync replies",
                raw::Counter::default(),
            ),
            bytes: context.register(
                "bytes",
                "bytes of accepted sync replies",
                raw::Counter::default(),
            ),
            last_valid_ms: context.register(
                "last_valid_reply_ms",
                "when the last accepted sync reply arrived, in ms since the Unix epoch",
                raw::Gauge::default(),
            ),
            progressed: Arc::new(Mutex::new(UNIX_EPOCH)),
        }
    }

    /// A valid reply that carried no state (an offer, blocks, pins), or the start itself:
    /// progress for D-9's deadline.
    pub fn touch(&self, now: SystemTime) {
        *self.progressed.lock() = now;
    }

    /// When the syncing start last progressed.
    pub fn progressed(&self) -> SystemTime {
        *self.progressed.lock()
    }

    fn valid(&self, now: SystemTime, operations: u64, bytes: u64) {
        self.touch(now);
        self.operations.inc_by(operations);
        self.bytes.inc_by(bytes);
        let ms = now
            .duration_since(UNIX_EPOCH)
            .map_or(0, |d| i64::try_from(d.as_millis()).unwrap_or(i64::MAX));
        self.last_valid_ms.set(ms);
    }

    /// The operations, bytes and last valid reply time so far.
    pub fn read(&self) -> (u64, u64, i64) {
        (
            self.operations.get(),
            self.bytes.get(),
            self.last_valid_ms.get(),
        )
    }
}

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
                relay.progress.valid(context.current(), operations, bytes);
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
