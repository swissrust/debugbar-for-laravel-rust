# Debugbar for Laravel Rust

[![crates.io](https://img.shields.io/crates/v/debugbar-for-laravel-rust.svg)](https://crates.io/crates/debugbar-for-laravel-rust)
[![docs.rs](https://img.shields.io/docsrs/debugbar-for-laravel-rust)](https://docs.rs/debugbar-for-laravel-rust)
[![tests](https://github.com/swissrust/debugbar-for-laravel-rust/actions/workflows/tests.yml/badge.svg)](https://github.com/swissrust/debugbar-for-laravel-rust/actions/workflows/tests.yml)
[![license](https://img.shields.io/crates/l/debugbar-for-laravel-rust.svg)](LICENSE.md)

See where every millisecond of a request went. A debugbar for [Laravel for Rust](https://github.com/laravel/rust-framework) that sits at the bottom of each page and shows what the request did: every query, cache hit, and outgoing call on one timeline, with the time your code ran kept apart from the time it waited.

![The debugbar's timeline: a request and its queries as a waterfall, each bar split into time on the thread and time waiting](https://raw.githubusercontent.com/swissrust/debugbar-for-laravel-rust/main/art/timeline.png)

Say the orders page takes 900 ms on your machine and you don't know why. Its handler loads twenty orders, and then the customer of each:

```rust
// src/http/handlers/orders.rs
let orders = db::query!("SELECT id, customer_id FROM orders ORDER BY id DESC LIMIT 20")
    .select()
    .await?;

for order in &orders {
    let customer_id: i64 = order.try_get("customer_id")?;
    let name = db::query!("SELECT name FROM customers WHERE id = {customer_id}")
        .scalar::<String>()
        .await?;
    // ...
}
```

Open the page, and the bar is at its bottom. Its **Queries** tab lists 21 queries, twenty of them marked `ran 20 times from this place`, and its **Insights** tab has one row that says what is wrong with them, and where:

```text
n plus one   The same query ran 20 times: SELECT name FROM customers   src/http/handlers/orders.rs:13:20
             WHERE id = ?. This looks like an N+1 query: load the
             records in one query instead.
```

The location is the file, line, and column of the `db::query!` that built the query. The bar shows SQL as it was sent, so the placeholder is `?` on SQLite and MySQL, and `$1` on PostgreSQL.

Click the location and your editor opens at that line. Pin the request as a baseline, load the customers in one query, reload the page, and the **Compare** tab shows what changed: duration, time on the thread, queries.

- **Async-aware.** Every span is timed twice: how long it existed, and how long it was actually polled. Slow code and slow I/O stop looking the same.
- **It tells you what is wrong.** N+1 queries, slow queries, failed operations, and code that blocks its thread are reported with the file and line.
- **Beyond the request.** Jobs, commands, and scheduled tasks get entries of their own, and a request's background tasks stay attached to it.
- **Agents read it too.** A built-in [MCP](https://modelcontextprotocol.io) endpoint gives a coding agent the same record you see.

The bar is a tool for development. It shows queries, headers, and the session of one request to whoever can reach the application, and it is off whenever `APP_DEBUG` is: see [Production](#production). Pick by the question you have:

| Your question | Package | Where it runs |
| --- | --- | --- |
| Why is the page I am working on slow, and which line is it? | **Debugbar** | Development: one request in depth |
| What did the application do at about three, and why did that job fail? | [Mini Scope](https://github.com/swissrust/mini-scope-for-laravel-rust) | Development and production: every request, job, and command of the last 24 hours |
| Is the application getting slower, blocking its threads, or leaking memory? | [Monitor](https://github.com/swissrust/monitor-for-laravel-rust) | Production: numbers per minute and per route |
| How many people visit, from where, and which pages do they read? | [Analytics](https://github.com/swissrust/analytics-for-laravel-rust) | Production: visitors, not requests |

## Contents

- [Installation](#installation)
- [The tabs](#the-tabs)
- [Insights](#insights)
- [Jobs, commands, and background work](#jobs-commands-and-background-work)
- [Sending values to the bar](#sending-values-to-the-bar)
- [Counting allocations](#counting-allocations)
- [Agents](#agents)
- [Configuration](#configuration)
- [Production](#production)
- [Compatibility](#compatibility)
- [How it works](#how-it-works)
- [Development](#development)

New to performance work in Laravel for Rust? Read [Fast, Correct Laravel for Rust Applications](https://github.com/swissrust/debugbar-for-laravel-rust/blob/main/docs/performance.md), a field guide to the common mistakes and how the bar shows each one.

## Installation

```shell
cargo add debugbar-for-laravel-rust
```

Register the provider in `src/app.rs`:

```rust
Application::configure()
    .with_providers(|providers| {
        providers.add(debugbar::DebugbarServiceProvider);
    })
```

That's all. Open any page of your application with `APP_DEBUG=true`, and the bar is at the bottom. It follows Inertia visits and other background requests on its own.

Applications without a database disable the default `database` feature:

```toml
debugbar-for-laravel-rust = { version = "1", default-features = false }
```

## The tabs

A tab appears when the request has something to show in it.

| Tab | What it shows |
| --- | --- |
| **Timeline** | Every `tracing` span as a waterfall: queries, transactions, cache and Redis operations, outgoing requests, mail, and your own `#[tracing::instrument]` functions, nested the way they ran. The bright part of a bar is time on the thread, the grey part is waiting. |
| **Insights** | What is worth a look, with a link to the place in your code. See [Insights](#insights). |
| **Queries** | SQL, connection, duration, and the line that built the query, with repeated queries marked. Bound values show their Rust type; a value appears only when the query binds it with `bind_visible`. |
| **Logs** | Every `tracing` event at `debug` and above, with its fields and the line that wrote it. |
| **Errors** | Every error Laravel reports, with its context messages, its causes, and where it was created. |
| **Messages** | Values you [send yourself](#sending-values-to-the-bar). |
| **Cache**, **HTTP**, **Mail** | The request's cache and Redis operations with hit or miss, outgoing requests with their status, and emails. |
| **Inertia** | The page component and the size of each prop, largest first. |
| **Request** | The matched route and its handler, the session, and the headers. Cookies, tokens, and secrets are hidden. |
| **Compare** | Pin an entry in the history as a baseline, open another, and see what changed: duration, time on the thread, queries, allocations. |
| **History** | The most recent entries, filtered by kind. They outlive a restart. |

Next to the tabs, the bar shows the request's duration, its time on the thread, its time in the database, and its allocations. Every file location is a link that opens your editor.

Every response also carries a `Server-Timing` header, so the browser's network panel shows the same totals, and an `x-debugbar-id` header that names its entry.

## Insights

| Insight | Reported when |
| --- | --- |
| **N+1 query** | The same read query is built at the same place five times or more, which is what loading a relationship in a loop looks like. |
| **Repeated query** | The same read query is built at the same place two to four times. |
| **Slow query** | A query takes longer than `DEBUGBAR_SLOW_QUERY_MS`. |
| **Blocking** | Code holds its thread longer than `DEBUGBAR_BLOCKING_MS` without yielding. On an async runtime that stalls every other request on the same worker, and nothing else will tell you. |
| **Failed operation** | A query, cache operation, outgoing request, or email fails. |

To find out where blocking code is, wrap the suspect function in a span. The insight then names the span and its line:

```rust
#[tracing::instrument(skip_all)]
fn build_summary(orders: &[Order]) -> Summary {
    // ...
}
```

## Jobs, commands, and background work

A job, a console command, or a scheduled task that runs outside a request gets an entry of its own, with its queries, spans, and log lines. Entries are files in `storage/debugbar`, so the bar in your browser also lists what `queue:work` recorded in its own process.

Work that a request starts with `task::background` or `task::spawn` is recorded with the request, even after the response was sent. Work moved to a bare `tokio::spawn` isn't, because nothing ties it to the request.

## Sending values to the bar

```rust
let total = debugbar::dump!(cart.total());

debugbar::message("cart", &cart);
```

`dump!` shows the expression, its type, and its value in the Messages tab, then gives the value back, like `dbg!`. `message` shows any `Debug` value under a label. Both do nothing when the bar is off.

For the two lines above, the Messages tab has two rows. Each shows the label, the value as `{:#?}` prints it, the type (for `dump!` only), and the file and line:

```text
cart.total()   4200                  i64   src/http/handlers/cart.rs:16
cart           Cart {                      src/http/handlers/cart.rs:18
                   customer_id: 7,
                   prices: [
                       1200,
                       3000,
                   ],
               }
```

## Counting allocations

Wrap the global allocator in `src/main.rs`, and the bar shows how many allocations and bytes each request cost:

```rust
#[cfg(debug_assertions)]
#[global_allocator]
static GLOBAL: debugbar::Allocator = debugbar::Allocator::system();
```

To keep another allocator underneath, wrap it instead:

```rust
#[cfg(debug_assertions)]
#[global_allocator]
static GLOBAL: debugbar::Allocator<mimalloc::MiMalloc> = debugbar::Allocator::new(mimalloc::MiMalloc);
```

The bar's own bookkeeping is left out of the count. Allocations a request makes on another task aren't counted.

## Agents

`POST /_debugbar/mcp` is a Model Context Protocol server over streamable HTTP. Point your coding agent at it, and it reads what the application did instead of guessing from the source:

```shell
claude mcp add --transport http debugbar http://localhost:8000/_debugbar/mcp
```

| Tool | What it returns |
| --- | --- |
| `get_insights` | The problems found in recent entries, each with its place in the code. |
| `list_entries` | The most recent requests, jobs, commands, and scheduled tasks. |
| `get_entry` | One entry, by ID or `latest`, with only the sections asked for. |

Asked *why is the orders page slow?*, the agent loads the page, calls `get_insights`, and gets the entry with what was found in it:

```json
[
  {
    "id": "000661bfd5a0c8da-14919-0",
    "kind": "request",
    "method": "GET",
    "path": "/orders",
    "insights": [
      {
        "kind": "n_plus_one",
        "severity": "warning",
        "message": "The same query ran 20 times: SELECT name FROM customers WHERE id = ?. This looks like an N+1 query: load the records in one query instead.",
        "location": "src/http/handlers/orders.rs:13:20"
      }
    ],
    "exceptions": []
  }
]
```

It then reads the queries with `get_entry` (`id: "latest"`, `sections: ["queries"]`). Each of the twenty looks like this, here on SQLite:

```json
{
  "connection": "sqlite",
  "driver": "sqlite",
  "sql": "SELECT name FROM customers WHERE id = ?",
  "bindings": ["core::option::Option<i64>"],
  "duration_ms": 0.074125,
  "start_ms": 0.465167,
  "location": "src/http/handlers/orders.rs:13:20",
  "read": true,
  "in_transaction": false
}
```

The agent fixes the handler, loads the page again, and checks that the insight is gone.

The same data is plain JSON at `GET /_debugbar/requests` and `GET /_debugbar/requests/{id}`.

The repository also ships an agent skill that tells an agent when to read the bar and how to act on what it finds. Copy [`.agents/skills/debugging-with-debugbar`](https://github.com/swissrust/debugbar-for-laravel-rust/tree/main/.agents/skills/debugging-with-debugbar) into your application's `.agents/skills/` directory, and list it in your `AGENTS.md`.

## Configuration

Everything is optional.

| Variable | Default | What it does |
| --- | --- | --- |
| `DEBUGBAR_ENABLED` | follows `APP_DEBUG` | Turns the bar on or off. When off, the package registers nothing. |
| `DEBUGBAR_MAX_REQUESTS` | `50` | How many recent entries are kept. |
| `DEBUGBAR_STORAGE` | `debugbar` | The directory entries are kept in, inside the storage directory. `memory` keeps them in memory only. |
| `DEBUGBAR_EDITOR` | `vscode` | The editor that file links open: `vscode`, `cursor`, `windsurf`, `zed`, `sublime`, `idea`, or a URL with `{file}` and `{line}`. |
| `DEBUGBAR_LOCAL_PATH` | the working directory | The project's directory on your machine, when the application runs somewhere else, such as in a container. |
| `DEBUGBAR_SLOW_QUERY_MS` | `100` | How long a query may take before it is reported as slow. |
| `DEBUGBAR_BLOCKING_MS` | `50` | How long code may hold its thread before it is reported as blocking. |
| `DEBUGBAR_HOSTS` | | Other hosts the bar's records may be read under, separated by commas, such as `shop.test`. `localhost`, IP addresses, and the host of `APP_URL` always may. |

The storage directory gets a `.gitignore` of its own. In tests, entries stay in memory unless `DEBUGBAR_STORAGE` names a directory.

## Production

The bar exposes queries, headers, and the session to anyone who can reach the application, so keep it off in production. It is off whenever `APP_DEBUG` is.

To leave it out of release builds entirely, make it an optional dependency behind a feature of your application:

```toml
[features]
debugbar = ["dep:debugbar-for-laravel-rust"]

[dependencies]
debugbar-for-laravel-rust = { version = "1", optional = true }
```

```rust
let app = Application::configure();

#[cfg(feature = "debugbar")]
let app = app.with_providers(|providers| {
    providers.add(debugbar::DebugbarServiceProvider);
});
```

A debug build runs several times slower than a release build, and the bar says so next to its timings. Compare entries with each other rather than with a target in milliseconds.

## Compatibility

| | |
| --- | --- |
| Laravel for Rust | `0.1` |
| Rust | 1.99 or newer |
| SQLite, PostgreSQL | Tested on every change. |
| MySQL, MariaDB | Compiles against the driver, but has no test run yet. |
| No database | Supported with `default-features = false`. |

The bar reads queries through the framework's own query listener, so it works the same on every driver the framework supports.

## How it works

- A `tracing` layer records spans and events. The framework already emits spans for queries, cache operations, outgoing requests, and mail, so the bar needs no collector per subsystem, and your own spans show up beside them.
- The layer notes each time a span is entered and exited. The sum is the span's time on the thread, and the longest single stretch is what the blocking insight looks at.
- A middleware wraps the request's future and measures each poll the same way, which gives the request's own totals even with no spans at all.
- The framework's query listener supplies each query's SQL, bindings, and the line in your code that built it.
- Entries are written as JSON files, which is how the web server sees what a queue worker recorded.

## Development

```shell
cargo test
```

The tests run against in-memory SQLite. To run them against another database, name it:

```shell
DEBUGBAR_TEST_DATABASE_URL=postgres://postgres@127.0.0.1/debugbar_test cargo test --test package
```

`cargo check` on the package alone needs `--no-default-features` or `--tests`, because the framework's `database` feature only compiles together with a driver, which the application chooses.

## License

Debugbar for Laravel Rust is open-sourced software licensed under the [MIT license](LICENSE.md). It is a community package and is not affiliated with Laravel.
