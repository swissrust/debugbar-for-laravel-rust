#![warn(missing_docs)]
//! A debugbar for [Laravel for Rust](https://github.com/laravel/rust-framework) applications.
//!
//! The bar sits at the bottom of every HTML page and shows what the request did: an async-aware
//! timeline of its `tracing` spans, its queries, log lines, and errors, the session, and the
//! Inertia page. It reports N+1 queries and code that blocks its thread, profiles jobs, commands,
//! and scheduled tasks, and serves all of it to coding agents over MCP.
//!
//! # Getting started
//!
//! Register [`DebugbarServiceProvider`] in `src/app.rs`:
//!
//! ```no_run
//! use laravel::Application;
//!
//! Application::configure().with_providers(|providers| {
//!     providers.add(debugbar::DebugbarServiceProvider);
//! });
//! ```
//!
//! The bar is on while `APP_DEBUG` is, and registers nothing otherwise. [`DebugbarConfig`] lists
//! the `DEBUGBAR_*` variables that change its behavior.
//!
//! # From your code
//!
//! - [`dump!`] and [`message`] send a value to the bar's messages tab.
//! - [`Allocator`] wraps the global allocator, so each request shows what it allocated.
//! - Any span you open, such as with `#[tracing::instrument]`, appears in the timeline with the
//!   time it ran and the time it waited.
//!
//! # What is recorded
//!
//! Each request, job, command, or scheduled task becomes an [`Entry`], kept in the [`Store`]:
//!
//! | Part | Type |
//! | --- | --- |
//! | Queries | [`Query`] |
//! | Spans of the timeline | [`Span`] |
//! | Log lines | [`Log`] |
//! | Reported errors | [`Exception`] |
//! | Values you sent | [`Message`] |
//! | Problems found | [`Insight`] |
//! | Time on the thread and allocations | [`Profile`] |
//!
//! # Reading it elsewhere
//!
//! Entries are JSON at `GET /_debugbar/requests` and `GET /_debugbar/requests/{id}`, and an MCP
//! server at `POST /_debugbar/mcp` offers them to coding agents as the tools `list_entries`,
//! `get_entry`, and `get_insights`.
//!
//! # Features
//!
//! - `database` (default): records queries. Disable it in an application without a database.

mod access;
mod collector;
mod config;
mod entry;
mod insights;
mod layer;
mod local;
/// The Model Context Protocol endpoint.
pub mod mcp;
mod messages;
/// The middleware that record each request. The provider registers them.
pub mod middleware;
mod profile;
mod provider;
/// The JSON endpoints the bar reads its entries from.
pub mod requests;
mod store;

pub use config::DebugbarConfig;
pub use entry::{
    Allocations, Entry, Exception, InertiaPage, InertiaProp, Insight, InsightKind, Kind, Log, Message, Profile, Query,
    Route, Severity, Span, Summary,
};
pub use insights::Limits;
pub use messages::{__dump, message};
pub use profile::Allocator;
pub use provider::DebugbarServiceProvider;
pub use store::Store;
