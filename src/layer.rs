use std::fmt::Debug;
use std::sync::Arc;
use std::time::{Duration, Instant};

use serde_json::{Map, Value};
use tracing::field::{Field, Visit};
use tracing::level_filters::LevelFilter;
use tracing::span::{Attributes, Id, Record};
use tracing::{Event, Level, Metadata};
use tracing_subscriber::Layer;
use tracing_subscriber::layer::Context;
use tracing_subscriber::registry::{LookupSpan, Registry};

use crate::collector::Collector;
use crate::entry::{Entry, Kind, Log, Span};
use crate::profile::pause_counting;
use crate::store::Store;

const UNTRACED_TARGET: &str = "laravel::untraced";

/// A `tracing` layer that records each entry's spans and log lines, and starts an entry of its own
/// for work that no request started: a job, a command, or a scheduled task.
pub(crate) struct Collect {
    pub(crate) store: Store,
}

/// What the layer keeps on a span while it is open.
struct Tracked {
    collector: Arc<Collector>,
    /// Set on the span that an entry was started for.
    starts: Option<Kind>,
    parent: Option<u64>,
    opened: Instant,
    entered: Option<Instant>,
    had_child_since_entered: bool,
    busy: Duration,
    longest_poll: Duration,
    /// Where the application asked for the span's work, when the span itself was opened inside Laravel.
    asked_at: Option<String>,
    fields: Map<String, Value>,
}

impl Layer<Registry> for Collect {
    fn max_level_hint(&self) -> Option<LevelFilter> {
        Some(LevelFilter::DEBUG)
    }

    fn on_new_span(&self, attributes: &Attributes<'_>, id: &Id, context: Context<'_, Registry>) {
        let _uncounted = pause_counting();
        let Some(span) = context.span(id) else {
            return;
        };
        if span.metadata().target() == UNTRACED_TARGET || *span.metadata().level() > Level::DEBUG {
            return;
        }

        let inherited = span.parent().and_then(|parent| {
            let collector = Arc::clone(&parent.extensions().get::<Tracked>()?.collector);
            Some((collector, parent.id().into_u64()))
        });
        let (collector, parent, starts) = match inherited {
            Some((collector, parent)) => (collector, Some(parent), None),
            None => match Collector::of_current_task() {
                Some(collector) => (collector, None, None),
                None => match kind_of_work(span.metadata()) {
                    Some(kind) => (Collector::start(&self.store), None, Some(kind)),
                    None => return,
                },
            },
        };

        let mut fields = Fields::default();
        attributes.record(&mut fields);

        span.extensions_mut().insert(Tracked {
            collector,
            starts,
            parent,
            opened: Instant::now(),
            entered: None,
            had_child_since_entered: false,
            busy: Duration::ZERO,
            longest_poll: Duration::ZERO,
            asked_at: None,
            fields: fields.rest,
        });
    }

    fn on_record(&self, id: &Id, values: &Record<'_>, context: Context<'_, Registry>) {
        let _uncounted = pause_counting();
        let Some(span) = context.span(id) else {
            return;
        };

        if let Some(tracked) = span.extensions_mut().get_mut::<Tracked>() {
            let mut fields = Fields {
                rest: std::mem::take(&mut tracked.fields),
                ..Fields::default()
            };
            values.record(&mut fields);
            tracked.fields = fields.rest;
        }
    }

    fn on_enter(&self, id: &Id, context: Context<'_, Registry>) {
        let Some(span) = context.span(id) else {
            return;
        };

        if let Some(tracked) = span.extensions_mut().get_mut::<Tracked>() {
            tracked.entered.get_or_insert_with(Instant::now);
            tracked.had_child_since_entered = false;
        }
        if let Some(parent) = span.parent()
            && let Some(tracked) = parent.extensions_mut().get_mut::<Tracked>()
        {
            tracked.had_child_since_entered = true;
        }
    }

    fn on_exit(&self, id: &Id, context: Context<'_, Registry>) {
        let Some(span) = context.span(id) else {
            return;
        };

        if let Some(tracked) = span.extensions_mut().get_mut::<Tracked>()
            && let Some(entered) = tracked.entered.take()
        {
            let poll = entered.elapsed();
            tracked.busy += poll;

            // A poll that ran a child span is the child's time to answer for...
            if !tracked.had_child_since_entered {
                tracked.longest_poll = tracked.longest_poll.max(poll);
            }
        }
    }

    fn on_close(&self, id: Id, context: Context<'_, Registry>) {
        let _uncounted = pause_counting();
        let Some(span) = context.span(&id) else {
            return;
        };
        let Some(tracked) = span.extensions_mut().remove::<Tracked>() else {
            return;
        };

        let metadata = span.metadata();
        let closed = Instant::now();
        let mut fields = tracked.fields;
        let failed = fields
            .remove("otel.status_code")
            .is_some_and(|status| status == "error");
        let name = match fields.remove("otel.name") {
            Some(Value::String(name)) => name,
            _ => metadata.name().to_owned(),
        };
        fields.remove("otel.kind");
        let duration_ms = closed.saturating_duration_since(tracked.opened).as_secs_f64() * 1000.0;

        let Some(kind) = tracked.starts else {
            tracked.collector.add_span(Span {
                id: id.into_u64(),
                parent: tracked.parent,
                kind: metadata.name().to_owned(),
                name,
                target: metadata.target().to_owned(),
                location: tracked.asked_at.or_else(|| location(metadata)),
                start_ms: tracked.collector.ms_since_start(tracked.opened),
                duration_ms,
                busy_ms: tracked.busy.as_secs_f64() * 1000.0,
                longest_poll_ms: tracked.longest_poll.as_secs_f64() * 1000.0,
                failed,
                fields,
            });
            return;
        };

        let recorded = tracked.collector.finish();
        let mut entry = Entry {
            id: tracked.collector.id.clone(),
            kind,
            method: kind.label().to_owned(),
            path: name,
            status: if failed { 500 } else { 200 },
            started_at: tracked.collector.started_at,
            duration_ms,
            profile: Some(crate::entry::Profile {
                busy_ms: tracked.busy.as_secs_f64() * 1000.0,
                longest_poll_ms: tracked.longest_poll.as_secs_f64() * 1000.0,
                polls: 0,
                allocations: None,
            }),
            route: None,
            session: None,
            inertia: None,
            queries: recorded.queries,
            spans: recorded.spans,
            logs: recorded.logs,
            messages: recorded.messages,
            exceptions: recorded.exceptions,
            insights: Vec::new(),
            request_headers: fields.into_iter().map(|(name, value)| (name, plain(&value))).collect(),
            response_headers: Vec::new(),
        };
        entry.insights = crate::insights::find(&entry, self.store.limits());
        self.store.push(entry);
    }

    fn on_event(&self, event: &Event<'_>, context: Context<'_, Registry>) {
        let metadata = event.metadata();

        // The queries tab already shows every statement...
        if *metadata.level() > Level::DEBUG || metadata.target().starts_with("sqlx") {
            return;
        }

        let _uncounted = pause_counting();
        let of_span = context.event_span(event).and_then(|span| {
            span.scope()
                .find_map(|span| Some(Arc::clone(&span.extensions().get::<Tracked>()?.collector)))
        });
        let Some(collector) = of_span.or_else(Collector::of_current_task) else {
            return;
        };

        let mut fields = Fields::default();
        event.record(&mut fields);

        collector.add_log(Log {
            level: metadata.level().to_string(),
            target: metadata.target().to_owned(),
            message: fields.message,
            location: location(metadata),
            at_ms: collector.elapsed_ms(),
            fields: fields.rest,
        });
    }
}

/// The collector of the entry that the current span, or the nearest span around it, belongs to.
pub(crate) fn collector_of_current_span() -> Option<Arc<Collector>> {
    tracing::Span::current()
        .with_subscriber(|(id, dispatch)| {
            let span = dispatch.downcast_ref::<Registry>()?.span(id)?;

            span.scope()
                .find_map(|span| Some(Arc::clone(&span.extensions().get::<Tracked>()?.collector)))
        })
        .flatten()
}

/// Points the current span at the application's code, when the span is of this kind.
#[cfg(feature = "database")]
pub(crate) fn locate_current_span(kind: &str, asked_at: &str) {
    tracing::Span::current().with_subscriber(|(id, dispatch)| {
        let span = dispatch.downcast_ref::<Registry>()?.span(id)?;

        if span.metadata().name() == kind {
            span.extensions_mut().get_mut::<Tracked>()?.asked_at = Some(asked_at.to_owned());
        }

        Some(())
    });
}

fn kind_of_work(metadata: &Metadata<'_>) -> Option<Kind> {
    match (metadata.target(), metadata.name()) {
        ("laravel::queue", "job") => Some(Kind::Job),
        ("laravel::console", "command") => Some(Kind::Command),
        ("laravel::schedule", "scheduled_task") => Some(Kind::ScheduledTask),
        _ => None,
    }
}

/// Where the span or event was written, unless that is inside a dependency, which says nothing
/// about the application.
fn location(metadata: &Metadata<'_>) -> Option<String> {
    let file = metadata.file()?;

    (!file.contains("/.cargo/")).then(|| format!("{file}:{}", metadata.line().unwrap_or(1)))
}

fn plain(value: &Value) -> String {
    match value {
        Value::String(text) => text.clone(),
        other => other.to_string(),
    }
}

#[derive(Default)]
struct Fields {
    message: String,
    rest: Map<String, Value>,
}

impl Fields {
    fn insert(&mut self, field: &Field, value: Value) {
        self.rest.insert(field.name().to_owned(), value);
    }
}

impl Visit for Fields {
    fn record_debug(&mut self, field: &Field, value: &dyn Debug) {
        if field.name() == "message" {
            self.message = format!("{value:?}");
        } else {
            self.insert(field, format!("{value:?}").into());
        }
    }

    fn record_str(&mut self, field: &Field, value: &str) {
        if field.name() == "message" {
            value.clone_into(&mut self.message);
        } else {
            self.insert(field, value.into());
        }
    }

    fn record_i64(&mut self, field: &Field, value: i64) {
        self.insert(field, value.into());
    }

    fn record_u64(&mut self, field: &Field, value: u64) {
        self.insert(field, value.into());
    }

    fn record_f64(&mut self, field: &Field, value: f64) {
        self.insert(field, value.into());
    }

    fn record_bool(&mut self, field: &Field, value: bool) {
        self.insert(field, value.into());
    }
}
