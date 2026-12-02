//! Who may read what the bar recorded.
//!
//! The bar runs on a developer's machine, where the only thing between its records and a page
//! on the internet is the browser. Such a page can't read another site's answers, unless it
//! makes its own name point at `127.0.0.1` (DNS rebinding): then the browser believes the
//! application is that page's own site. The request still names the host it was made to,
//! though, so the bar only answers to hosts the application is known by.

use laravel::config::Section;
use laravel::http::{Next, Request, Response, middleware};

use crate::config::DebugbarConfig;
use crate::local::is_asked_locally;

/// Lets a request read the bar's records when it was made to the application under one of its
/// own names, and not by a page on another site. Others get a 404.
///
/// This keeps pages in the developer's browser out. It doesn't keep out somebody who can reach
/// the server and writes the `Host` header themselves: the bar belongs on a machine only its
/// developer reaches.
#[middleware]
pub async fn local(config: Section<DebugbarConfig>, request: Request, next: Next) -> laravel::Result<Response> {
    if !is_asked_locally(&request, config.hosts.as_deref().unwrap_or_default()) {
        tracing::warn!(target: "debugbar", host = request.header("host").unwrap_or_default(), "A request for the debugbar's records was refused. Add the host to DEBUGBAR_HOSTS if it is yours.");
        laravel::abort!(404);
    }

    Ok(next.run(request).await)
}
