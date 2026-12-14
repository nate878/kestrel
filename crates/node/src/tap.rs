//! The sim's view of a running engine (decision 0048; under `test-utils` only, like D-2's
//! charge): Simplex's reports and marshal's deliveries, seen as the engine's own reporters see
//! them. The engine's behaviour is unchanged: each wrapper calls its tap, then forwards the same
//! activity to the node's reporter and returns what it returns.

use crate::block::{Block, Commit};
use commonware_actor::Feedback;
use commonware_consensus::Reporter;
use commonware_consensus::marshal::Update;
use commonware_consensus::simplex::types::Activity;
use kestrel_consensus::scheme::Scheme;
use std::sync::Arc;

/// One Simplex report, as the node's reporter receives it.
pub type Reports = Activity<Scheme, Commit>;

/// What the sim sees: each activity Simplex reports, and each finalized block marshal delivers,
/// before the node's application takes it.
#[derive(Clone)]
pub struct Tap {
    pub activity: Arc<dyn Fn(&Reports) + Send + Sync>,
    pub delivered: Arc<dyn Fn(&Block) + Send + Sync>,
}

/// Simplex's reporter, tapped.
#[derive(Clone)]
pub struct Reported<R> {
    inner: R,
    tap: Option<Tap>,
}

impl<R> Reported<R> {
    pub const fn new(inner: R, tap: Option<Tap>) -> Self {
        Self { inner, tap }
    }
}

impl<R: Reporter<Activity = Activity<Scheme, Commit>>> Reporter for Reported<R> {
    type Activity = Activity<Scheme, Commit>;

    fn report(&mut self, activity: Self::Activity) -> Feedback {
        if let Some(tap) = &self.tap {
            (tap.activity)(&activity);
        }
        self.inner.report(activity)
    }
}

/// Marshal's reporter (the application), tapped.
#[derive(Clone)]
pub struct Delivered<R> {
    inner: R,
    tap: Option<Tap>,
}

impl<R> Delivered<R> {
    pub const fn new(inner: R, tap: Option<Tap>) -> Self {
        Self { inner, tap }
    }
}

impl<R: Reporter<Activity = Update<Block>>> Reporter for Delivered<R> {
    type Activity = Update<Block>;

    fn report(&mut self, activity: Self::Activity) -> Feedback {
        if let (Some(tap), Update::Block(block, _)) = (&self.tap, &activity) {
            (tap.delivered)(block.inner());
        }
        self.inner.report(activity)
    }
}
