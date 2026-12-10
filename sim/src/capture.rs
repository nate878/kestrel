//! What a run says about itself beyond its reporters: panics (T13 asserts the exact Patch 4
//! stop) and the peer blocks CW logs with their reasons (V10 asserts which comparison blocked).
//! The panic buffer is per thread and the log subscriber is installed per thread
//! (`tracing::subscriber::with_default`), so tests in parallel threads do not mix.

use std::cell::RefCell;
use std::sync::{Arc, Once};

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

thread_local! {
    /// The panics raised on this thread inside `panics_during`; `None` outside it.
    static PANICS: RefCell<Option<Vec<Panic>>> = const { RefCell::new(None) };
}

/// Runs `f` and returns, with its result, every panic raised on this thread while it ran. One
/// hook serves the whole process and records into the current thread's buffer, so tests run in
/// parallel threads (`cargo test`) each see only their own. A deterministic run executes every
/// task on the thread that starts it.
pub fn panics_during<R>(f: impl FnOnce() -> R) -> (R, Vec<Panic>) {
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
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
            PANICS.with(|panics| {
                if let Some(panics) = panics.borrow_mut().as_mut() {
                    panics.push(Panic { file, message });
                }
            });
            previous(info);
        }));
    });
    PANICS.with(|panics| *panics.borrow_mut() = Some(Vec::new()));
    let result = f();
    let seen = PANICS.with(|panics| panics.borrow_mut().take().unwrap_or_default());
    (result, seen)
}

/// One peer block CW logged (`commonware_p2p::block!`): the peer's `Debug` form and the reason.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Block {
    pub peer: String,
    pub reason: String,
    /// The source file and line of the `block!` call: which check blocked.
    pub file: String,
    pub line: u32,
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
            let metadata = event.metadata();
            self.0.lock().push(Block {
                peer,
                reason: fields.message,
                file: metadata.file().unwrap_or_default().to_owned(),
                line: metadata.line().unwrap_or_default(),
            });
        }
    }

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}
