use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

/// What the debug bar recorded for one request, job, command, or scheduled task.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entry {
    pub id: String,
    pub kind: Kind,
    /// The HTTP method of a request, or the kind's name for other work, such as `JOB`.
    pub method: String,
    /// The path and query of a request, or the name of a job, command, or scheduled task.
    pub path: String,
    pub status: u16,
    /// Milliseconds since the Unix epoch.
    pub started_at: u64,
    pub duration_ms: f64,
    pub profile: Option<Profile>,
    pub route: Option<Route>,
    pub session: Option<Map<String, Value>>,
    pub inertia: Option<InertiaPage>,
    pub queries: Vec<Query>,
    pub spans: Vec<Span>,
    pub logs: Vec<Log>,
    pub messages: Vec<Message>,
    pub exceptions: Vec<Exception>,
    pub insights: Vec<Insight>,
    pub request_headers: Vec<(String, String)>,
    pub response_headers: Vec<(String, String)>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Kind {
    Request,
    Job,
    Command,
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

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Summary {
    pub id: String,
    pub kind: Kind,
    pub method: String,
    pub path: String,
    pub status: u16,
    pub started_at: u64,
    pub duration_ms: f64,
    pub queries: usize,
    pub logs: usize,
    pub exceptions: usize,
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
    pub busy_ms: f64,
    pub longest_poll_ms: f64,
    pub polls: u32,
    /// Counted only when the application installs [`Allocator`](crate::Allocator).
    pub allocations: Option<Allocations>,
}

#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct Allocations {
    pub count: u64,
    pub bytes: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Route {
    pub uri: String,
    pub handler: String,
    pub params: Vec<(String, String)>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InertiaPage {
    pub component: String,
    pub url: String,
    pub version: Option<String>,
    pub props: Vec<InertiaProp>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InertiaProp {
    pub name: String,
    pub kind: String,
    pub bytes: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Query {
    pub connection: String,
    pub driver: String,
    pub sql: String,
    pub bindings: Vec<String>,
    pub duration_ms: f64,
    pub start_ms: f64,
    pub location: String,
    pub read: bool,
    pub in_transaction: bool,
}

/// One `tracing` span: a query, a cache or Redis operation, an outgoing request, an email, or a
/// span of the application's own.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Span {
    pub id: u64,
    pub parent: Option<u64>,
    /// What the span is, such as `db_query`, `cache`, `http_client`, or a function's name.
    pub kind: String,
    /// What the span did, such as `SELECT users` or `cache.get`.
    pub name: String,
    pub target: String,
    pub location: Option<String>,
    pub start_ms: f64,
    pub duration_ms: f64,
    /// The time the span's code ran. The rest of its duration, it waited.
    pub busy_ms: f64,
    pub longest_poll_ms: f64,
    pub failed: bool,
    pub fields: Map<String, Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Log {
    pub level: String,
    pub target: String,
    pub message: String,
    pub location: Option<String>,
    pub at_ms: f64,
    pub fields: Map<String, Value>,
}

/// A value the application sent to the bar with [`dump!`](crate::dump) or [`message`](crate::message).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Message {
    pub label: String,
    pub type_name: Option<String>,
    pub value: String,
    pub location: String,
    pub at_ms: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Exception {
    pub message: String,
    pub status: u16,
    /// The error's context messages, the error, and its causes.
    pub chain: Vec<String>,
    pub location: Option<String>,
    pub at_ms: f64,
}

/// Something about the entry worth a look, such as an N+1 query or code that blocked its thread.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Insight {
    pub kind: InsightKind,
    pub severity: Severity,
    pub message: String,
    pub location: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InsightKind {
    NPlusOne,
    RepeatedQuery,
    SlowQuery,
    Blocking,
    FailedSpan,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Severity {
    Info,
    Warning,
}
