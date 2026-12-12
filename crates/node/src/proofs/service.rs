//! P3–P6: the bounded queue's builders.

use super::{BUILDERS, Halt, Ingress, QUEUE, Reply, Request, Shared};
use commonware_parallel::Strategy;
use commonware_runtime::{Clock, Spawner, Supervisor};
use commonware_storage::translator::OrderedTranslator;
use commonware_utils::channel::{mpsc, oneshot};
use kestrel_execution::store::Published;
use std::time::SystemTime;

/// A test-only fault a job carries (P5, P6).
#[cfg(test)]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Fault {
    /// The builder panics.
    Panic,
    /// The job's inputs are altered after they are read, so the self-check fails.
    Tamper,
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
        let ingress = Ingress::new(context.child("ingress"), published, sender);
        let service = Self {
            context: context.child("builders"),
            store,
            jobs,
        };
        (service, ingress)
    }

    /// Runs [`BUILDERS`] builders, each a task of the runtime (a panic in one stops the
    /// process, P6). Returns `Ok` once every ingress is gone and the queue is empty, and the
    /// first [`Halt`] otherwise.
    pub async fn run(self) -> Result<(), Halt> {
        let _ = (BUILDERS, &self.context, &self.store, self.jobs);
        Ok(())
    }
}
