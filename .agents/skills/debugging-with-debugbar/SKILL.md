---
name: debugging-with-debugbar
description: Reads what the debug bar recorded for the application's requests, jobs, and commands instead of guessing from the source. Use when a page or endpoint is slow, fails, or runs too many queries, and after changing a handler, query, job, or middleware to check what the change does at run time.
---

# Debugging with the Debug Bar

The application has `debugbar-for-laravel-rust` installed. While `APP_DEBUG` is on, it records every request, job, command, and scheduled task: queries, `tracing` spans, log lines, reported errors, and the problems it found in them. Read that record before reasoning from the code.

## 1. Read the Record

Use the `debugbar` MCP tools when they are connected:

| Tool | Use it to |
| --- | --- |
| `get_insights` | See the problems in recent entries. Start here. |
| `list_entries` | Find an entry by path, status, or kind (`request`, `job`, `command`, `scheduled_task`). |
| `get_entry` | Read one entry by ID or `latest`. Pass only the `sections` you need: `insights`, `queries`, `spans`, `logs`, `messages`, `exceptions`, `route`, `session`, `inertia`, `headers`. |

Without the MCP tools, read the same data over HTTP from the running application: `GET /_debugbar/requests` lists the entries, and `GET /_debugbar/requests/latest` or `/_debugbar/requests/{id}` returns one. Entries are also JSON files in `storage/debugbar/`, one per entry, which is where a queue worker's jobs appear.

Nothing is recorded until the work runs. Make the request first, with the application running, then read its entry. Every response names its entry in the `x-debugbar-id` header.

## 2. Read the Numbers Correctly

- `duration_ms` is wall time. `profile.busy_ms` is the time the code held its thread; the rest was waiting for I/O. A slow entry with low `busy_ms` waits on the database or the network, so look at its queries and spans. A slow entry with high `busy_ms` computes, so look at the code.
- Every span has the same pair: `duration_ms` and `busy_ms`. `longest_poll_ms` is the longest it held the thread without yielding.
- A debug build runs several times slower than a release build. Compare entries with each other, not with a target in milliseconds.
- Bound query values show as their Rust type unless the query binds them with `bind_visible`.

## 3. Act on the Insights

| Insight | What it means | Fix |
| --- | --- | --- |
| `n_plus_one` | The same query ran five times or more from one place, usually a relationship loaded in a loop. | Eager load the relationship, or use `with_count` when only the count is needed. |
| `repeated_query` | The same query ran more than once from one place. | Load once and reuse the result. |
| `slow_query` | A query took longer than `DEBUGBAR_SLOW_QUERY_MS`. | Check its filters and indexes. |
| `blocking` | Code held its thread longer than `DEBUGBAR_BLOCKING_MS`, which stalls every other request on that thread. | Move CPU-bound or synchronous work into `task::spawn_blocking`, or use the async API. |
| `failed_span` | A query, cache operation, outgoing request, or email failed. | Read the entry's `exceptions` and `logs`. |

Each insight carries a `location` in the application's code. After a fix, run the request again and confirm the insight is gone.

## 4. Look Inside the Code

- To see a value at run time, use `debugbar::dump!(expression)`, which records the expression, its type, and its value in the entry's `messages` and gives the value back. Prefer it to `println!` or `dbg!`, and remove it before finishing.
- To see where time goes inside a function, wrap it in a span with `#[tracing::instrument(skip_all)]`. It then appears in the entry's `spans` with its own `busy_ms`, and the queries inside it become its children.
- Work started with `task::background` or `task::spawn` is recorded with the request that started it. Work moved to a bare `tokio::spawn` is not.
