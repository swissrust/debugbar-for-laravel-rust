//! A debug bar for Laravel for Rust applications.
//!
//! Register [`DebugbarServiceProvider`] in `src/app.rs` to see the timeline, queries, log lines,
//! errors, and headers of every request in a bar at the bottom of each page.

mod collector;
mod config;
mod entry;
mod insights;
mod layer;
pub mod mcp;
mod messages;
pub mod middleware;
mod profile;
mod provider;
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
