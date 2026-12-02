//! What the bar records: an [`Entry`] and the parts it is made of.
//!
//! Every type here serializes to the JSON that `GET /_debugbar/requests/{id}` and the MCP tools
//! return, and that the entry's file in the storage directory holds.

use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What the debug bar recorded for one request, job, command, or scheduled task.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    /// Sorts by start time. A response names its entry's ID in the `x-debugbar-id` header.
    pub id: String,
    /// What kind of work the entry is.
    pub kind: Kind,
    /// The HTTP method of a request, or the kind's name for other work, such as `JOB`.
    pub method: String,
    /// The path and query of a request, or the name of a job, command, or scheduled task.
    pub path: String,
    /// The response's status. Other work has `200`, or `500` when it failed.
    pub status: u16,
    /// Milliseconds since the Unix epoch.
    pub started_at: u64,
    /// Wall time, from the first middleware to the response, or from the span's start to its end.
    pub duration_ms: f64,
    /// How the work used its thread.
    pub profile: Option<Profile>,
    /// The route the request matched. `None` for other work, and for a request no route matched.
    pub route: Option<Route>,
    /// The session as the request left it, with secrets hidden. `None` without a session.
    pub session: Option<Map<String, Value>>,
    /// The Inertia page the response carried, if it carried one.
    pub inertia: Option<InertiaPage>,
    /// The queries, in the order they finished.
    pub queries: Vec<Query>,
    /// The `tracing` spans, in the order they closed.
    pub spans: Vec<Span>,
    /// The `tracing` events at `debug` and above.
    pub logs: Vec<Log>,
    /// The values the application sent with [`dump!`](crate::dump) and [`message`](crate::message).
    pub messages: Vec<Message>,
    /// The errors Laravel reported.
    pub exceptions: Vec<Exception>,
    /// What about the entry is worth a look.
    pub insights: Vec<Insight>,
    /// A request's headers, with credentials hidden. For other work, the fields of its span, such
    /// as a job's ID, queue, and attempt.
    pub request_headers: Vec<(String, String)>,
    /// The response's headers, with credentials hidden.
    pub response_headers: Vec<(String, String)>,
}

/// What kind of work an [`Entry`] records.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    /// An HTTP request in the `web` or `api` group.
    Request,
    /// One attempt of a queued job that ran outside a request.
    Job,
    /// A console command, except long-running ones such as `serve` and `queue:work`.
    Command,
    /// A scheduled task.
    ScheduledTask,
}

impl Kind {
    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Request => "REQUEST",
            Self::Job => "JOB",
            Self::Command => "COMMAND",
            Self::ScheduledTask => "SCHEDULE",
        }
    }
}

/// An [`Entry`] in short, as the history lists it.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    /// The entry's ID.
    pub id: String,
    /// What kind of work the entry is.
    pub kind: Kind,
    /// The HTTP method of a request, or the kind's name for other work.
    pub method: String,
    /// The path and query of a request, or the name of other work.
    pub path: String,
    /// The response's status, or `200` or `500` for other work.
    pub status: u16,
    /// Milliseconds since the Unix epoch.
    pub started_at: u64,
    /// Wall time in milliseconds.
    pub duration_ms: f64,
    /// How many queries the entry has.
    pub queries: usize,
    /// How many log lines the entry has.
    pub logs: usize,
    /// How many reported errors the entry has.
    pub exceptions: usize,
    /// How many insights the entry has.
    pub insights: usize,
}

impl From<&Entry> for Summary {
    fn from(entry: &Entry) -> Self {
        Self {
            id: entry.id.clone(),
            kind: entry.kind,
            method: entry.method.clone(),
            path: entry.path.clone(),
            status: entry.status,
            started_at: entry.started_at,
            duration_ms: entry.duration_ms,
            queries: entry.queries.len(),
            logs: entry.logs.len(),
            exceptions: entry.exceptions.len(),
            insights: entry.insights.len(),
        }
    }
}

/// How the request's future used its thread: the time it ran, as opposed to waiting for I/O.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct Profile {
    /// The time the work held a thread. The rest of the entry's duration, it waited.
    pub busy_ms: f64,
    /// The longest the work held a thread without yielding.
    pub longest_poll_ms: f64,
    /// How often the runtime polled the request's future. `0` for work other than requests.
    pub polls: u32,
    /// Counted only when the application installs [`Allocator`](crate::Allocator).
    pub allocations: Option<Allocations>,
}

/// How much a request allocated on its own task.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allocations {
    /// How many allocations.
    pub count: u64,
    /// How many bytes, counting only the growth of a reallocation.
    pub bytes: u64,
}

/// The route a request matched.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    /// The route's URI pattern, such as `/users/{user}`.
    pub uri: String,
    /// The handler's path, such as `app::http::handlers::users::show`.
    pub handler: String,
    /// The route's parameters and their values in this request.
    pub params: Vec<(String, String)>,
}

/// The Inertia page a response carried.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InertiaPage {
    /// The page component, such as `Posts/Index`.
    pub component: String,
    /// The page's URL.
    pub url: String,
    /// The asset version.
    pub version: Option<String>,
    /// The page's props, largest first.
    pub props: Vec<InertiaProp>,
}

/// One prop of an [`InertiaPage`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InertiaProp {
    /// The prop's name.
    pub name: String,
    /// What the prop holds, such as `string` or `array of 25`.
    pub kind: String,
    /// The size of the prop's JSON.
    pub bytes: usize,
}

/// One database query.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Query {
    /// The name of the connection the query ran on.
    pub connection: String,
    /// The connection's driver, such as `postgres` or `sqlite`.
    pub driver: String,
    /// The SQL as sent, with placeholders.
    pub sql: String,
    /// Each bound value's Rust type, or the value itself when the query binds it with `bind_visible`.
    pub bindings: Vec<String>,
    /// How long the database took, not counting the wait for a pooled connection.
    pub duration_ms: f64,
    /// When the query started, in milliseconds since the entry's start.
    pub start_ms: f64,
    /// Where the application built the query, such as `src/http/handlers/posts.rs:24:10`.
    pub location: String,
    /// Whether a read method ran the query.
    pub read: bool,
    /// Whether the query joined a transaction open on its connection.
    pub in_transaction: bool,
}

/// One `tracing` span: a query, a cache or Redis operation, an outgoing request, an email, or a
/// span of the application's own.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Span {
    /// Unique among the entry's spans.
    pub id: u64,
    /// The ID of the span this one ran inside, or `None` at the top of the entry.
    pub parent: Option<u64>,
    /// What the span is, such as `db_query`, `cache`, `http_client`, or a function's name.
    pub kind: String,
    /// What the span did, such as `SELECT users` or `cache.get`.
    pub name: String,
    /// The span's `tracing` target, such as `laravel::db` or the application's module.
    pub target: String,
    /// Where the application asked for the span's work. `None` when only a dependency knows.
    pub location: Option<String>,
    /// When the span opened, in milliseconds since the entry's start.
    pub start_ms: f64,
    /// How long the span was open.
    pub duration_ms: f64,
    /// The time the span's code ran. The rest of its duration, it waited.
    pub busy_ms: f64,
    /// The longest the span's own code held a thread without yielding.
    pub longest_poll_ms: f64,
    /// Whether the span's work failed.
    pub failed: bool,
    /// The span's fields, such as `cache.key` and `cache.hit`, or `url` and `status`.
    pub fields: Map<String, Value>,
}

/// One `tracing` event.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Log {
    /// The event's level, such as `INFO`.
    pub level: String,
    /// The event's `tracing` target, usually the module that wrote it.
    pub target: String,
    /// The event's message.
    pub message: String,
    /// Where the application wrote the event. `None` when a dependency wrote it.
    pub location: Option<String>,
    /// When the event was written, in milliseconds since the entry's start.
    pub at_ms: f64,
    /// The event's other fields.
    pub fields: Map<String, Value>,
}

/// A value the application sent to the bar with [`dump!`](crate::dump) or [`message`](crate::message).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    /// The label given to `message`, or the expression given to `dump!`.
    pub label: String,
    /// The value's Rust type, for `dump!`.
    pub type_name: Option<String>,
    /// The value's pretty `Debug` output.
    pub value: String,
    /// Where the application sent the value.
    pub location: String,
    /// When the value was sent, in milliseconds since the entry's start.
    pub at_ms: f64,
}

/// An error Laravel reported.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exception {
    /// The error's message.
    pub message: String,
    /// The status the error renders as.
    pub status: u16,
    /// The error's context messages, the error, and its causes.
    pub chain: Vec<String>,
    /// Where the error was created.
    pub location: Option<String>,
    /// When the error was reported, in milliseconds since the entry's start.
    pub at_ms: f64,
}

/// Something about the entry worth a look, such as an N+1 query or code that blocked its thread.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Insight {
    /// What was found.
    pub kind: InsightKind,
    /// How much it matters.
    pub severity: Severity,
    /// What was found, in a sentence, with what to do about it.
    pub message: String,
    /// The place in the application's code, when the bar knows it.
    pub location: Option<String>,
}

/// What an [`Insight`] found.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsightKind {
    /// The same query was built at the same place five times or more.
    NPlusOne,
    /// The same query was built at the same place more than once.
    RepeatedQuery,
    /// A query took longer than `DEBUGBAR_SLOW_QUERY_MS`.
    SlowQuery,
    /// Code held its thread longer than `DEBUGBAR_BLOCKING_MS` without yielding.
    Blocking,
    /// A query, cache operation, outgoing request, or email failed.
    FailedSpan,
}

/// How much an [`Insight`] matters.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    /// Worth knowing.
    Info,
    /// Worth fixing.
    Warning,
}
