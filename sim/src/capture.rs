//! What a run says about itself beyond its reporters: panics (T13 asserts the exact Patch 4
//! stop) and the peer blocks CW logs with their reasons (V10 asserts which comparison blocked).
//! Both are process-wide; nextest runs each test in its own process.

use std::sync::Arc;

use commonware_utils::sync::Mutex;
use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Level, Metadata};

/// One panic: the file it was raised in and its message.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Panic {
    pub file: String,
    pub message: String,
}

/// Records every panic from here on, then hands it to the previous hook.
pub fn panics() -> Arc<Mutex<Vec<Panic>>> {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let record = seen.clone();
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        let payload = info.payload();
        let message = payload
            .downcast_ref::<&str>()
            .map(|s| (*s).to_owned())
            .or_else(|| payload.downcast_ref::<String>().cloned())
            .unwrap_or_default();
        let file = info
            .location()
            .map(|l| l.file().to_owned())
            .unwrap_or_default();
        record.lock().push(Panic { file, message });
        previous(info);
    }));
    seen
}

/// One peer block CW logged (`commonware_p2p::block!`): the peer's `Debug` form and the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub peer: String,
    pub reason: String,
}

/// A tracing subscriber that keeps every warning carrying a `peer` field: what the `block!`
/// macro logs before it blocks. Install it with `tracing::subscriber::with_default`.
#[derive(Clone, Default)]
pub struct Blocks(pub Arc<Mutex<Vec<Block>>>);

#[derive(Default)]
struct Fields {
    peer: Option<String>,
    message: String,
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn std::fmt::Debug) {
        match field.name() {
            "peer" => self.peer = Some(format!("{value:?}")),
            "message" => self.message = format!("{value:?}"),
            _ => {}
        }
    }
}

impl tracing::Subscriber for Blocks {
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if self.enabled(metadata) {
            Interest::always()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        metadata.is_event() && *metadata.level() == Level::WARN
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn event(&self, event: &Event<'_>) {
        let mut fields = Fields::default();
        event.record(&mut fields);
        if let Some(peer) = fields.peer {
            self.0.lock().push(Block {
                peer,
                reason: fields.message,
            });
        }
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}
