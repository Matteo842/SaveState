//! Turns `tracing` events of our crates into lines. Spans are not used.

use std::fmt::{self, Write as _};

use tracing::field::{Field, Visit};
use tracing::span::{Attributes, Id, Record};
use tracing::subscriber::Interest;
use tracing::{Event, Metadata};

use crate::LOG;
use crate::line::Level;

pub(crate) struct Subscriber;

/// Our crates only. What a library logs is made for its own developers: the
/// HTTP client, for one, may log addresses and headers.
fn is_ours(metadata: &Metadata<'_>) -> bool {
    let target = metadata.target();
    target.starts_with("ss_") || target.starts_with("savestate")
}

impl tracing::Subscriber for Subscriber {
    fn register_callsite(&self, metadata: &'static Metadata<'static>) -> Interest {
        if is_ours(metadata) {
            // Asked each time: developer mode goes on and off.
            Interest::sometimes()
        } else {
            Interest::never()
        }
    }

    fn enabled(&self, metadata: &Metadata<'_>) -> bool {
        is_ours(metadata)
            && *metadata.level() <= tracing::Level::DEBUG
            && LOG
                .get()
                .is_some_and(|log| log.takes(metadata.level().into()))
    }

    fn event(&self, event: &Event<'_>) {
        if let Some(log) = LOG.get() {
            let text = crate::work::mark() + &text_of(event);
            log.add(Level::from(event.metadata().level()), &text);
        }
    }

    fn new_span(&self, _: &Attributes<'_>) -> Id {
        Id::from_u64(1)
    }

    fn record(&self, _: &Id, _: &Record<'_>) {}

    fn record_follows_from(&self, _: &Id, _: &Id) {}

    fn enter(&self, _: &Id) {}

    fn exit(&self, _: &Id) {}
}

/// `message (name=value, name=value)`.
fn text_of(event: &Event<'_>) -> String {
    let mut words = Words::default();
    event.record(&mut words);
    if words.fields.is_empty() {
        words.message
    } else if words.message.is_empty() {
        words.fields
    } else {
        format!("{} ({})", words.message, words.fields)
    }
}

#[derive(Default)]
struct Words {
    message: String,
    fields: String,
}

impl Words {
    fn field(&mut self, name: &str, value: fmt::Arguments<'_>) {
        if !self.fields.is_empty() {
            self.fields.push_str(", ");
        }
        let _ = write!(self.fields, "{name}={value}");
    }
}

impl Visit for Words {
    fn record_debug(&mut self, field: &Field, value: &dyn fmt::Debug) {
        if field.name() == "message" {
            let _ = write!(self.message, "{value:?}");
        } else {
            self.field(field.name(), format_args!("{value:?}"));
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            self.message.push_str(value);
        } else {
            self.field(field.name(), format_args!("{value:?}"));
        }
    }
}
