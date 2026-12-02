use std::collections::BTreeMap;

use crate::entry::{Entry, Insight, InsightKind, Query, Severity};

const N_PLUS_ONE_AT: usize = 5;

/// The durations past which the bar reports a query as slow and code as blocking.
#[derive(Debug, Clone, Copy)]
pub struct Limits {
    /// How long a query may take, in milliseconds.
    pub slow_query_ms: f64,
    /// How long code may hold its thread without yielding, in milliseconds.
    pub blocking_ms: f64,
}

/// What about an entry is worth a look: repeated and slow queries, code that held its thread, and
/// operations that failed.
pub(crate) fn find(entry: &Entry, limits: Limits) -> Vec<Insight> {
    let mut insights = repeated_queries(&entry.queries);

    insights.extend(
        entry
            .queries
            .iter()
            .filter(|query| query.duration_ms >= limits.slow_query_ms)
            .map(|query| Insight {
                kind: InsightKind::SlowQuery,
                severity: Severity::Warning,
                message: format!("A query took {:.0} ms: {}", query.duration_ms, shortened(&query.sql)),
                location: Some(query.location.clone()),
            }),
    );
    insights.extend(blocking(entry, limits));
    insights.extend(entry.spans.iter().filter(|span| span.failed).map(|span| Insight {
        kind: InsightKind::FailedSpan,
        severity: Severity::Warning,
        message: format!("{} failed.", span.name),
        location: span.location.clone(),
    }));

    insights
}

/// The same statement built at the same place, over and over, is what loading a relationship
/// inside a loop looks like.
fn repeated_queries(queries: &[Query]) -> Vec<Insight> {
    let mut repeats: BTreeMap<(&str, &str), usize> = BTreeMap::new();
    for query in queries.iter().filter(|query| query.read) {
        *repeats.entry((&query.location, &query.sql)).or_default() += 1;
    }

    repeats
        .into_iter()
        .filter(|(_, times)| *times > 1)
        .map(|((location, sql), times)| {
            let (kind, severity, advice) = if times >= N_PLUS_ONE_AT {
                (
                    InsightKind::NPlusOne,
                    Severity::Warning,
                    " This looks like an N+1 query: load the records in one query instead.",
                )
            } else {
                (InsightKind::RepeatedQuery, Severity::Info, "")
            };

            Insight {
                kind,
                severity,
                message: format!("The same query ran {times} times: {}.{advice}", shortened(sql)),
                location: Some(location.to_owned()),
            }
        })
        .collect()
}

fn blocking(entry: &Entry, limits: Limits) -> Vec<Insight> {
    let in_spans: Vec<Insight> = entry
        .spans
        .iter()
        .filter(|span| span.longest_poll_ms >= limits.blocking_ms)
        .map(|span| Insight {
            kind: InsightKind::Blocking,
            severity: Severity::Warning,
            message: format!(
                "{} held its thread for {:.0} ms without yielding, which stalls every other request on that thread. \
                 Move the work to `spawn_blocking` or await inside it.",
                span.name, span.longest_poll_ms
            ),
            location: span.location.clone(),
        })
        .collect();

    if !in_spans.is_empty() {
        return in_spans;
    }

    entry
        .profile
        .iter()
        .filter(|profile| profile.longest_poll_ms >= limits.blocking_ms)
        .map(|profile| Insight {
            kind: InsightKind::Blocking,
            severity: Severity::Warning,
            message: format!(
                "The handler held its thread for {:.0} ms without yielding, which stalls every other request on that \
                 thread. Wrap the suspect code in a `tracing` span to see where.",
                profile.longest_poll_ms
            ),
            location: None,
        })
        .collect()
}

fn shortened(sql: &str) -> String {
    const LIMIT: usize = 120;

    if sql.chars().count() <= LIMIT {
        return sql.to_owned();
    }

    let mut short: String = sql.chars().take(LIMIT).collect();
    short.push('…');
    short
}
