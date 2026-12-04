# Changelog

## 2.0.0

- Needs Laravel for Rust 0.2. An application on Laravel for Rust 0.1 stays on version 1 of this package. Nothing else changes: no code or configuration of an application needs to be touched for this package.

All notable changes to this package are documented here. The package follows [semantic versioning](https://semver.org).

## 1.0.4

- Works with Laravel for Rust 0.1.5, which keeps the matched route in a new place: the bar shows each request's route, its parameters, and its handler again.

## 1.0.3

Security fixes from an audit of the package.

- Secrets in a request's address were recorded as they were, while the same names were hidden in headers and the session. Query values such as `token`, `signature`, `api_key`, and an OAuth `code` are hidden now, in the path, in `Referer` and `Location`, and in an Inertia page's address. So is a route parameter that is a secret by its name, such as the `{token}` of a password reset.
- The check that keeps other sites' pages out reads the request's own `Host` header. Behind a proxy the application trusts, the framework takes `X-Forwarded-Host` for the host, which a page in the browser could write. A forwarded host has to be one of the application's own names too.
- The files under `storage/debugbar` are readable by their owner only.

## 1.0.2

Security fixes. They matter while the bar is on, which is on a developer's machine.

- The bar's records (`/_debugbar/requests` and its MCP endpoint) are only read under the application's own names: `localhost`, an IP address, the host of `APP_URL`, and the hosts in the new `DEBUGBAR_HOSTS`. Before, a page on the internet could point its own name at your machine (DNS rebinding) and read them through your browser. Requests from another site are refused too.
- Secrets in the session are hidden however deep they are nested, not only at the top.
- A query that names a secret column, such as `password` or `remember_token`, is recorded without the values it was run with.
- `Proxy-Authorization`, `X-Api-Key`, and every header whose name tells of a token, a key, a secret, or a signature are hidden.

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
