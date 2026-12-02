# Debugbar for Laravel for Rust

A debug bar for [Laravel for Rust](https://github.com/laravel/rust-framework) applications. It shows what every request did in a bar at the bottom of each HTML page: an async-aware timeline, queries, log lines, errors, the session, and the Inertia page. It follows Inertia visits and other background requests, profiles jobs, commands, and scheduled tasks, and lets coding agents read all of it over MCP.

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

Applications without a database disable the default `database` feature:

```toml
debugbar-for-laravel-rust = { version = "0.2", default-features = false }
```

## What it records

- **Timeline**: every `tracing` span of the request as a waterfall: queries, cache and Redis operations, outgoing requests, mail, and your own `#[tracing::instrument]` functions. Each bar shows how long the span ran on its thread and how long it waited, which is the difference between slow code and slow I/O.
- **Insights**: the same query built at the same place five times or more (an N+1 query), slow queries, operations that failed, and code that held its thread without yielding, which stalls every other request on that thread.
- **Queries**: SQL, connection, duration, and the place in your code that built the query. Bound values show their Rust type; a value appears only when the query binds it with `bind_visible`.
- **Logs**: every `tracing` event at `debug` and above, with its fields and the place that wrote it.
- **Errors**: every error Laravel reports, with its context, its causes, and where it was created.
- **Messages**: values you send yourself (see below).
- **Cache, HTTP, Mail**: tabs that appear when the request used them.
- **Inertia**: the page component and each prop's size, largest first.
- **Request**: the matched route and its handler, the session, and the headers, with cookies, tokens, and secrets hidden.
- **History**: the most recent entries, which outlive a restart. Pick one as a baseline to compare another against: duration, time on the thread, queries, and allocations.

The bar also adds a `Server-Timing` header to every response, so the browser's network panel shows the same totals.

Work that a request starts with `task::background` or `task::spawn` is recorded with the request, even after the response was sent. Work moved to a bare `tokio::spawn` isn't, because nothing ties it to the request.

### Jobs, commands, and scheduled tasks

A job, a console command, or a scheduled task that runs outside a request gets an entry of its own, with its queries, spans, and log lines. Entries are files in `storage/debugbar`, so the bar in the browser also lists what `queue:work` recorded in its own process.

### Sending values to the bar

```rust
let total = debugbar::dump!(cart.total());

debugbar::message("cart", &cart);
```

`dump!` shows the expression, its type, and its value, then gives the value back, like `dbg!`. Both do nothing when the bar is off.

### Counting allocations

Wrap the global allocator in `src/main.rs`, and the bar shows how many allocations and bytes each request cost:

```rust
#[cfg(debug_assertions)]
#[global_allocator]
static GLOBAL: debugbar::Allocator<mimalloc::MiMalloc> = debugbar::Allocator::new(mimalloc::MiMalloc);
```

`debugbar::Allocator::system()` wraps the system allocator instead. Allocations a request makes on another task aren't counted.

## Agents

`POST /_debugbar/mcp` is a [Model Context Protocol](https://modelcontextprotocol.io) server over streamable HTTP. Point your coding agent at it, and it reads what the application did instead of guessing:

```shell
claude mcp add --transport http debugbar http://localhost:8000/_debugbar/mcp
```

| Tool | What it returns |
| --- | --- |
| `list_entries` | The most recent requests, jobs, commands, and scheduled tasks. |
| `get_entry` | One entry, by ID or `latest`, with only the sections asked for. |
| `get_insights` | The problems found in recent entries, each with its place in the code. |

### A skill for your agent

The repository ships an agent skill that tells a coding agent when to read the bar and how to act on what it finds. Copy [`.agents/skills/debugging-with-debugbar`](https://github.com/swissrust/debugbar-for-laravel-rust/tree/main/.agents/skills/debugging-with-debugbar) into your application's `.agents/skills/` directory, and list it in your `AGENTS.md`.

## Configuration

| Variable | Default | What it does |
| --- | --- | --- |
| `DEBUGBAR_ENABLED` | follows `APP_DEBUG` | Turns the bar on or off. When off, the package registers nothing. |
| `DEBUGBAR_MAX_REQUESTS` | `50` | How many recent entries are kept. |
| `DEBUGBAR_STORAGE` | `debugbar` | The directory entries are kept in, inside the storage directory. `memory` keeps them in memory only. |
| `DEBUGBAR_EDITOR` | `vscode` | The editor that file links open: `vscode`, `cursor`, `windsurf`, `zed`, `sublime`, `idea`, or a URL with `{file}` and `{line}`. |
| `DEBUGBAR_LOCAL_PATH` | the working directory | The project's directory on your machine, when the application runs somewhere else, such as in a container. |
| `DEBUGBAR_SLOW_QUERY_MS` | `100` | How long a query may take before it is reported as slow. |
| `DEBUGBAR_BLOCKING_MS` | `50` | How long code may hold its thread before it is reported as blocking. |

The bar exposes queries, headers, and the session, so keep it off in production. To leave it out of release builds entirely, make it an optional dependency behind a feature of your application, and register the provider under `#[cfg(feature = "...")]`.

A debug build runs several times slower than a release build, and the bar says so next to its timings.

## Development

```shell
cargo test
```

`cargo check` on the package alone needs `--no-default-features` or `--tests`, because the framework's `database` feature only compiles together with a driver.
