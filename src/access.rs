//! Who may read what the bar recorded.
//!
//! The bar runs on a developer's machine, where the only thing between its records and a page
//! on the internet is the browser. Such a page can't read another site's answers, unless it
//! makes its own name point at `127.0.0.1` (DNS rebinding): then the browser believes the
//! application is that page's own site. The request still names the host it was made to,
//! though, so the bar only answers to hosts the application is known by.

use std::net::IpAddr;

use laravel::config::Section;
use laravel::http::{Next, Request, Response, middleware};

use crate::config::DebugbarConfig;

/// Lets a request read the bar's records when it was made to the application under one of its
/// own names, and not by a page on another site. Anyone else gets a 404.
#[middleware]
pub async fn local(config: Section<DebugbarConfig>, request: Request, next: Next) -> laravel::Result<Response> {
    let host = request.host().to_ascii_lowercase();
    let host = host.trim_start_matches('[').trim_end_matches(']').trim_end_matches('.');
    let own = laravel::config::config().app.url.to_ascii_lowercase();

    let known = is_always_local(host)
        || host_of(&own) == host
        || config
            .hosts
            .as_deref()
            .unwrap_or_default()
            .split(',')
            .any(|allowed| allowed.trim().eq_ignore_ascii_case(host));
    let from_another_site = request.header("sec-fetch-site") == Some("cross-site")
        || request
            .header("origin")
            .is_some_and(|origin| !origin.eq_ignore_ascii_case(&request.origin()));

    if !known || from_another_site {
        tracing::warn!(target: "debugbar", host, "A request for the debugbar's records was refused. Add the host to DEBUGBAR_HOSTS if it is yours.");
        laravel::abort!(404);
    }

    Ok(next.run(request).await)
}

/// An address can't be made to point elsewhere, and `localhost` never leaves the machine.
fn is_always_local(host: &str) -> bool {
    host == "localhost" || host.ends_with(".localhost") || host.parse::<IpAddr>().is_ok()
}

fn host_of(url: &str) -> &str {
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    let authority = authority.rsplit_once('@').map_or(authority, |(_, host)| host);

    match authority.strip_prefix('[') {
        Some(bracketed) => bracketed.split(']').next().unwrap_or_default(),
        None => authority.split(':').next().unwrap_or_default(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_host_of_an_address_is_read() {
        assert_eq!(host_of("https://shop.test:8443/path"), "shop.test");
        assert_eq!(host_of("http://[::1]:8000"), "::1");
        assert_eq!(host_of("shop.test"), "shop.test");
    }

    #[test]
    fn only_names_that_can_not_be_pointed_elsewhere_are_always_local() {
        assert!(is_always_local("localhost"));
        assert!(is_always_local("app.localhost"));
        assert!(is_always_local("127.0.0.1"));
        assert!(is_always_local("192.168.1.20"));
        assert!(is_always_local("::1"));
        assert!(!is_always_local("attacker.example"));
        assert!(!is_always_local("localhost.attacker.example"));
    }
}
