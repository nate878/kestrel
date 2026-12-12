//! P3–P6: the bounded queue's builders.

use super::{
    BUILDERS, DEADLINE, Halt, Ingress, QUEUE, Reply, Request, Shared,
    build::{self, Refused},
};
use commonware_parallel::Strategy;
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::{
    channel::{mpsc, oneshot},
    sync::AsyncMutex,
};
use kestrel_execution::{
    state::Key,
    store::{Expired, Published, ReceiptInputs, StateInputs},
};
use std::sync::{
    Arc,
    atomic::{AtomicBool, Ordering},
};
use std::time::SystemTime;
use tracing::error;

/// A test-only fault a job carries (P5, P6).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// The builder panics.
    Panic,
    /// The job's inputs are altered after they are read, so the self-check fails.
    Tamper,
    /// Proof serving is disabled (as if by the other builder) while this job is built.
    DisableWhileBuilding,
    /// Reading the job's inputs fails as a store error would.
    StoreError,
}

/// The panic message of [`Fault::Panic`].
#[cfg(test)]
pub(super) const PANIC_FAULT: &str = "test fault: a proof builder panics";

/// A queued request, with its admission time and where its answer goes.
pub struct Job {
    pub(super) request: Request,
    pub(super) admitted: SystemTime,
    pub(super) reply: oneshot::Sender<Reply>,
    pub(super) fault: Option<Fault>,
}

#[cfg(not(test))]
#[derive(Clone, Copy, Debug)]
pub(super) enum Fault {}

/// The proof builders.
pub struct Service<E, T, S>
where
    E: commonware_storage::Context + Spawner,
    T: OrderedTranslator,
    S: Strategy,
{
    context: E,
    store: Shared<E, T, S>,
    jobs: mpsc::Receiver<Job>,
    /// Set when a proof fails its own check; shared with the ingress (P5).
    disabled: Arc<AtomicBool>,
}

impl<E, T, S> Service<E, T, S>
where
    E: commonware_storage::Context + Spawner + Clock + Supervisor,
    T: OrderedTranslator,
    S: Strategy,
{
    /// The service over `store`, and the ingress that feeds it.
    pub fn new(context: E, store: Shared<E, T, S>, published: Published) -> (Self, Ingress<E>) {
        let (sender, jobs) = mpsc::channel(QUEUE);
        let disabled = Arc::new(AtomicBool::new(false));
        let ingress = Ingress::new(
            context.child("ingress"),
            published,
            sender,
            disabled.clone(),
        );
        let service = Self {
            context: context.child("builders"),
            store,
            jobs,
            disabled,
        };
        (service, ingress)
    }

    /// Runs [`BUILDERS`] builders, each a task of the runtime (a panic in one stops the
    /// process, P6). Returns `Ok` once every ingress is gone and the queue is empty, and the
    /// first [`Halt`] otherwise.
    pub async fn run(self) -> Result<(), Halt> {
        let jobs = Arc::new(AsyncMutex::new(self.jobs));
        let (done, mut finished) = mpsc::channel(BUILDERS);
        let mut builders = Vec::with_capacity(BUILDERS);
        for _ in 0..BUILDERS {
            let (jobs, store, done) = (jobs.clone(), self.store.clone(), done.clone());
            let disabled = self.disabled.clone();
            builders.push(
                self.context
                    .child("builder")
                    .spawn(move |context| async move {
                        let result = builder(context, jobs, store, disabled).await;
                        let _ = done.send(result).await;
                    }),
            );
        }
        drop((done, jobs));
        while let Some(result) = finished.recv().await {
            if let Err(halt) = result {
                // Stop every builder before returning, so none keeps serving. Their queue then
                // closes, and the ingress answers every request `busy`.
                for builder in &builders {
                    builder.abort();
                }
                for builder in builders {
                    let _ = builder.await;
                }
                return Err(halt);
            }
        }
        Ok(())
    }
}

/// Takes jobs until the queue closes; stops at the first [`Halt`].
async fn builder<E, T, S>(
    context: E,
    jobs: Arc<AsyncMutex<mpsc::Receiver<Job>>>,
    store: Shared<E, T, S>,
    disabled: Arc<AtomicBool>,
) -> Result<(), Halt>
where
    E: commonware_storage::Context + Spawner + Clock,
    T: OrderedTranslator,
    S: Strategy,
{
    loop {
        let Some(job) = jobs.lock().await.recv().await else {
            return Ok(());
        };
        let Job {
            request,
            admitted,
            reply,
            fault,
        } = job;
        if let Some(answer) = serve(&context, &store, &disabled, request, admitted, fault).await? {
            // Checked again just before sending, without a lock (P5).
            let answer = if disabled.load(Ordering::Acquire) {
                Reply::Busy
            } else {
                answer
            };
            let _ = reply.send(answer);
        }
    }
}

/// Whether a job admitted at `admitted` is past its deadline at `now`; a clock that went
/// backwards since admission counts as late (P3).
pub(super) fn late(now: SystemTime, admitted: SystemTime) -> bool {
    now.duration_since(admitted)
        .map_or(true, |waited| waited > DEADLINE)
}

/// What a job copies out of the store in its one read at the published tip (P1, P4).
enum Inputs {
    State(Box<StateInputs>, Key),
    Receipt(ReceiptInputs, u64, u32),
    Expired,
}

/// One job: its deadline checked when a builder takes it, its inputs copied under the read
/// lock, then built and checked without it.
async fn serve<E, T, S>(
    context: &E,
    store: &Shared<E, T, S>,
    disabled: &AtomicBool,
    request: Request,
    admitted: SystemTime,
    fault: Option<Fault>,
) -> Result<Option<Reply>, Halt>
where
    E: commonware_storage::Context + Spawner + Clock,
    T: OrderedTranslator,
    S: Strategy,
{
    if disabled.load(Ordering::Acquire) || late(context.current(), admitted) {
        return Ok(Some(Reply::Busy));
    }
    store_fault(fault)?;
    let inputs = {
        let slot = store.read().await;
        let Some(store) = slot.as_ref() else {
            return Err(Halt("the store is gone after a failed commit".into()));
        };
        match request {
            Request::State { account } => Inputs::State(
                Box::new(store.state_inputs(&account).await.map_err(read)?),
                account,
            ),
            Request::Receipt { height, index } => {
                match store.receipt_inputs(height).await.map_err(read)? {
                    Ok(inputs) => Inputs::Receipt(inputs, height, index),
                    Err(Expired) => Inputs::Expired,
                }
            }
        }
    };
    inject(fault, disabled);
    let built = match inputs {
        Inputs::Expired => Ok(Reply::Expired),
        Inputs::State(inputs, account) => build::state(*inputs, &account),
        Inputs::Receipt(inputs, height, index) => {
            build::receipt(tamper(inputs, fault), height, index)
        }
    };
    match built {
        Ok(reply) => Ok(Some(reply)),
        Err(Refused(why)) => {
            disabled.store(true, Ordering::Release);
            error!(
                %why,
                "ALARM: a proof failed the node's own check; proof serving is disabled on this \
                 node until it restarts, and it keeps validating"
            );
            Ok(None)
        }
    }
}

/// A store read that fails: storage errors and corruption both stop the node.
fn read(e: kestrel_execution::store::Error) -> Halt {
    Halt(format!("reading proof inputs: {e}"))
}

/// Runs a test fault while a job is built: a panic (P6), or serving disabled meanwhile (P5).
#[allow(clippy::panic)]
fn inject(fault: Option<Fault>, disabled: &AtomicBool) {
    #[cfg(test)]
    match fault {
        Some(Fault::Panic) => panic!("{}", PANIC_FAULT),
        Some(Fault::DisableWhileBuilding) => disabled.store(true, Ordering::Release),
        _ => {}
    }
    let _ = (fault, disabled);
}

/// A test fault standing for a store error while reading a job's inputs (P5).
fn store_fault(fault: Option<Fault>) -> Result<(), Halt> {
    #[cfg(test)]
    if fault == Some(Fault::StoreError) {
        return Err(Halt("test fault: a store error".into()));
    }
    let _ = fault;
    Ok(())
}

/// Applies a test fault that alters a receipt after it is read (P5).
#[allow(unused_mut)]
fn tamper(mut inputs: ReceiptInputs, fault: Option<Fault>) -> ReceiptInputs {
    #[cfg(test)]
    if fault == Some(Fault::Tamper)
        && let Some(first) = inputs.block.receipts.first_mut()
    {
        first[1] ^= 1;
    }
    let _ = fault;
    inputs
}
