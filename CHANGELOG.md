# Changelog

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 1.0.1

- Document every public type and field, and add a getting-started guide to the crate's documentation.
- Add a guide to fast, correct Laravel for Rust applications in [`docs/performance.md`](docs/performance.md).
- Run the tests on GitHub Actions against SQLite and PostgreSQL.

## 1.0.0

- Test against PostgreSQL as well as SQLite.
- Rewrite the README.

## 0.2.0

- Add the timeline: every `tracing` span as a waterfall, split into time on the thread and time waiting.
- Add insights for N+1 queries, repeated and slow queries, blocking code, and failed operations.
- Record jobs, commands, and scheduled tasks as entries of their own, and a request's background tasks with the request.
- Count each request's allocations with `debugbar::Allocator`.
- Add the Errors, Messages, Cache, HTTP, Mail, Inertia, and Compare tabs, and the route and session to the Request tab.
- Add `debugbar::dump!` and `debugbar::message`.
- Keep entries on disk, so they outlive a restart and are shared between processes.
- Add an MCP endpoint at `POST /_debugbar/mcp`, and an agent skill.
- Add a `Server-Timing` header, editor links, and a light theme.

## 0.1.0

- The first version: queries, log lines, headers, and a history of recent requests.
