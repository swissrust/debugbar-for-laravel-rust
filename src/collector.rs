use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Instant, SystemTime, UNIX_EPOCH};

use serde_json::{Map, Value};

use crate::entry::{Exception, Log, Message, Query, Route, Span};
use crate::store::Store;

#[cfg(feature = "database")]
const MAX_QUERIES: usize = 1000;
const MAX_SPANS: usize = 2000;
const MAX_LOGS: usize = 500;
const MAX_MESSAGES: usize = 200;

tokio::task_local! {
    static CURRENT: Arc<Collector>;
}

/// Everything recorded while one request, job, command, or scheduled task runs.
pub(crate) struct Collector {
    pub(crate) id: String,
    pub(crate) started_at: u64,
    started: Instant,
    store: Store,
    recorded: Mutex<Recorded>,
}

#[derive(Default)]
pub(crate) struct Recorded {
    pub(crate) queries: Vec<Query>,
    pub(crate) spans: Vec<Span>,
    pub(crate) logs: Vec<Log>,
    pub(crate) messages: Vec<Message>,
    pub(crate) exceptions: Vec<Exception>,
    pub(crate) route: Option<Route>,
    pub(crate) session: Option<Map<String, Value>>,
    is_stored: bool,
}

impl Collector {
    pub(crate) fn start(store: &Store) -> Arc<Self> {
        let since_epoch = SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default();

        Arc::new(Self {
            id: next_id(since_epoch.as_micros()),
            started_at: u64::try_from(since_epoch.as_millis()).unwrap_or(u64::MAX),
            started: Instant::now(),
            store: store.clone(),
            recorded: Mutex::default(),
        })
    }

    /// The collector of the work this code runs in: the request of the current task, or else the
    /// work that the current span belongs to, such as a job or a request's background task.
    pub(crate) fn of_current() -> Option<Arc<Self>> {
        Self::of_current_task().or_else(crate::layer::collector_of_current_span)
    }

    pub(crate) fn of_current_task() -> Option<Arc<Self>> {
        CURRENT.try_with(Arc::clone).ok()
    }

    pub(crate) async fn scope<F: Future>(self: &Arc<Self>, work: F) -> F::Output {
        CURRENT.scope(Arc::clone(self), work).await
    }

    pub(crate) fn elapsed_ms(&self) -> f64 {
        self.ms_since_start(Instant::now())
    }

    pub(crate) fn ms_since_start(&self, instant: Instant) -> f64 {
        instant.saturating_duration_since(self.started).as_secs_f64() * 1000.0
    }

    #[cfg(feature = "database")]
    pub(crate) fn add_query(&self, query: Query) {
        self.record(|recorded| push_within(&mut recorded.queries, query, MAX_QUERIES));
    }

    pub(crate) fn add_span(&self, span: Span) {
        self.record(|recorded| push_within(&mut recorded.spans, span, MAX_SPANS));
    }

    pub(crate) fn add_log(&self, log: Log) {
        self.record(|recorded| push_within(&mut recorded.logs, log, MAX_LOGS));
    }

    pub(crate) fn add_message(&self, message: Message) {
        self.record(|recorded| push_within(&mut recorded.messages, message, MAX_MESSAGES));
    }

    pub(crate) fn add_exception(&self, exception: Exception) {
        self.record(|recorded| push_within(&mut recorded.exceptions, exception, MAX_LOGS));
    }

    /// Records a change. Once the entry is stored, the change goes to the stored entry, which is
    /// how a background task's queries reach the request that started it.
    pub(crate) fn record(&self, change: impl FnOnce(&mut Recorded)) {
        let mut recorded = self.recorded.lock().unwrap_or_else(PoisonError::into_inner);
        change(&mut recorded);

        if !recorded.is_stored {
            return;
        }

        let late = std::mem::replace(
            &mut *recorded,
            Recorded {
                is_stored: true,
                ..Recorded::default()
            },
        );
        drop(recorded);

        self.store.amend(&self.id, |entry| {
            entry.queries.extend(late.queries);
            entry.spans.extend(late.spans);
            entry.logs.extend(late.logs);
            entry.messages.extend(late.messages);
            entry.exceptions.extend(late.exceptions);
        });
    }

    /// Takes what was recorded so far, to store it as the entry.
    pub(crate) fn finish(&self) -> Recorded {
        let mut recorded = self.recorded.lock().unwrap_or_else(PoisonError::into_inner);

        std::mem::replace(
            &mut *recorded,
            Recorded {
                is_stored: true,
                ..Recorded::default()
            },
        )
    }
}

fn push_within<T>(items: &mut Vec<T>, item: T, limit: usize) {
    if items.len() < limit {
        items.push(item);
    }
}

// IDs sort by start time, which is the order the store keeps and prunes entries in...
fn next_id(micros_since_epoch: u128) -> String {
    static COUNTER: AtomicU64 = AtomicU64::new(0);

    format!(
        "{micros_since_epoch:016x}-{:x}-{:x}",
        std::process::id(),
        COUNTER.fetch_add(1, Ordering::Relaxed)
    )
}

#[cfg(feature = "database")]
pub(crate) fn record_query(query: &laravel::db::QueryInfo) {
    let _uncounted = crate::profile::pause_counting();

    let Some(collector) = Collector::of_current() else {
        return;
    };

    let location = query.location.to_string();
    if !location.contains("/.cargo/") {
        crate::layer::locate_current_span("db_query", &location);
    }

    let duration_ms = query.elapsed.as_secs_f64() * 1000.0;
    // Which binding belongs to which column isn't known here, so a query that names a secret
    // column shows none of its values.
    let touches_a_secret = crate::middleware::touches_a_secret(&query.sql);
    let bindings = query
        .bindings
        .iter()
        .map(|binding| match touches_a_secret {
            true => crate::middleware::HIDDEN.to_owned(),
            false => binding.value.clone().unwrap_or_else(|| binding.type_name.to_owned()),
        })
        .collect();

    collector.add_query(Query {
        connection: query.connection.clone(),
        driver: format!("{:?}", query.driver).to_lowercase(),
        sql: query.sql.clone(),
        bindings,
        duration_ms,
        start_ms: (collector.elapsed_ms() - duration_ms).max(0.0),
        location,
        read: query.read,
        in_transaction: query.joined_transaction,
    });
}
