use axum::body::{Body, to_bytes};
use laravel::config::Section;
use laravel::container::Inject;
use laravel::http::{HeaderMap, Next, Request, Response, header, middleware};
use laravel::routing::CurrentRoute;
use serde_json::{Map, Value};

use crate::collector::Collector;
use crate::config::DebugbarConfig;
use crate::entry::{Entry, InertiaPage, InertiaProp, Kind, Query, Route};
use crate::profile::Profiled;
use crate::store::Store;

const ID_HEADER: &str = "x-debugbar-id";
const HIDDEN_HEADERS: [&str; 4] = ["authorization", "proxy-authorization", "cookie", "set-cookie"];
/// What the name of a header or a session value holds when its value is a secret.
const SECRET_NAMES: [&str; 7] = [
    "token",
    "password",
    "passwd",
    "secret",
    "key",
    "signature",
    "credential",
];
/// What a query names when one of its values is a secret. Narrower, since `key` is in half of
/// all SQL.
const SECRET_COLUMNS: [&str; 7] = [
    "token",
    "password",
    "passwd",
    "secret",
    "api_key",
    "private_key",
    "credential",
];
pub(crate) const HIDDEN: &str = "********";

/// What a query string names when its value lets someone in: the code of an OAuth callback,
/// the signature of a signed address.
const SECRET_PARAMETERS: [&str; 4] = ["code", "state", "sig", "otp"];

/// An address without the secrets its query string carries. A signed link, a reset token, or an
/// API key in an address is as much a secret as one in a header.
fn without_query_secrets(address: &str) -> String {
    let Some((before, query)) = address.split_once('?') else {
        return address.to_owned();
    };
    let (query, fragment) = query.split_once('#').unwrap_or((query, ""));
    let query: Vec<String> = query
        .split('&')
        .map(|pair| match pair.split_once('=') {
            Some((name, _)) if names_a_secret(name) || SECRET_PARAMETERS.contains(&name.to_lowercase().as_str()) => {
                format!("{name}={HIDDEN}")
            }
            _ => pair.to_owned(),
        })
        .collect();
    let fragment = if fragment.is_empty() {
        String::new()
    } else {
        format!("#{fragment}")
    };

    format!("{before}?{}{fragment}", query.join("&"))
}

/// Hides the route's parameters that are secrets by their name, such as the `{token}` of a
/// password reset, in the parameters and in the addresses they are part of.
fn hide_route_secrets(route: &mut Route, addresses: &mut [&mut String]) {
    for (name, value) in &mut route.params {
        if !names_a_secret(name) || value.is_empty() {
            continue;
        }
        for address in addresses.iter_mut() {
            let (path, rest) = match address.find(['?', '#']) {
                Some(at) => address.split_at(at),
                None => (address.as_str(), ""),
            };
            let path: Vec<&str> = path
                .split('/')
                .map(|segment| if segment == value.as_str() { HIDDEN } else { segment })
                .collect();
            **address = format!("{}{rest}", path.join("/"));
        }
        *value = HIDDEN.to_owned();
    }
}

/// Whether a name tells that its value is a secret.
fn names_a_secret(name: &str) -> bool {
    let name = name.to_lowercase();

    SECRET_NAMES.iter().any(|secret| name.contains(secret))
}

/// Whether a query reads or writes a column that holds secrets.
pub(crate) fn touches_a_secret(sql: &str) -> bool {
    let sql = sql.to_lowercase();

    SECRET_COLUMNS.iter().any(|column| sql.contains(column))
}

/// Records the request for the debugbar and adds the bar to HTML pages.
#[middleware]
pub async fn record_request(
    store: Inject<Store>,
    config: Section<DebugbarConfig>,
    request: Request,
    next: Next,
) -> laravel::Result<Response> {
    if request.path().starts_with("/_debugbar/") {
        return Ok(next.run(request).await);
    }

    let collector = Collector::start(&store);
    let method = request.method().to_string();
    let path = request
        .uri()
        .path_and_query()
        .map_or_else(|| request.path().to_owned(), ToString::to_string);
    let mut path = without_query_secrets(&path);
    let request_headers = visible(request.headers());

    let (response, profile) = Profiled::new(collector.scope(next.run(request))).await;
    let duration_ms = collector.elapsed_ms();
    let recorded = collector.finish();

    let response = response.with_header(ID_HEADER, collector.id.as_str()).with_header(
        "server-timing",
        server_timing(duration_ms, profile.busy_ms, &recorded.queries),
    );
    let (response, mut inertia) = read_page(response, &collector.id, &config).await?;
    let mut route = recorded.route;
    if let Some(page) = &mut inertia {
        page.url = without_query_secrets(&page.url);
    }
    if let Some(route) = &mut route {
        match &mut inertia {
            Some(page) => hide_route_secrets(route, &mut [&mut path, &mut page.url]),
            None => hide_route_secrets(route, &mut [&mut path]),
        }
    }

    let mut entry = Entry {
        id: collector.id.clone(),
        kind: Kind::Request,
        method,
        path,
        status: response.status().as_u16(),
        started_at: collector.started_at,
        duration_ms,
        profile: Some(profile),
        route,
        session: recorded.session,
        inertia,
        queries: recorded.queries,
        spans: recorded.spans,
        logs: recorded.logs,
        messages: recorded.messages,
        exceptions: recorded.exceptions,
        insights: Vec::new(),
        request_headers,
        response_headers: visible(response.headers()),
    };
    entry.insights = crate::insights::find(&entry, store.limits());
    store.push(entry);

    Ok(response)
}

/// Records what only the innermost middleware sees: the matched route and the session.
#[middleware]
pub async fn inspect_request(request: Request, next: Next) -> Response {
    let Some(collector) = Collector::of_current_task() else {
        return next.run(request).await;
    };

    let route = request.extension::<CurrentRoute>().map(|route| Route {
        uri: route.uri().to_owned(),
        handler: route.handler().to_owned(),
        params: route.params().to_vec(),
    });
    let session = request.session().ok().cloned();
    collector.record(|recorded| recorded.route = route);

    let response = next.run(request).await;

    if let Some(session) = session {
        collector.record(|recorded| recorded.session = Some(without_secrets(session.all())));
    }

    response
}

fn server_timing(duration_ms: f64, busy_ms: f64, queries: &[Query]) -> String {
    let in_database: f64 = queries.iter().map(|query| query.duration_ms).sum();

    format!(
        r#"total;dur={duration_ms:.2}, busy;dur={busy_ms:.2};desc="On the thread", db;dur={in_database:.2};desc="{} queries""#,
        queries.len()
    )
}

fn visible(headers: &HeaderMap) -> Vec<(String, String)> {
    headers
        .iter()
        .map(|(name, value)| {
            let value = if HIDDEN_HEADERS.contains(&name.as_str()) || names_a_secret(name.as_str()) {
                HIDDEN.to_owned()
            } else {
                // `Referer` and `Location` are addresses, with whatever their query carries.
                without_query_secrets(&String::from_utf8_lossy(value.as_bytes()))
            };

            (name.to_string(), value)
        })
        .collect()
}

fn without_secrets(mut session: Map<String, Value>) -> Map<String, Value> {
    hide_secrets(&mut session);

    session
}

/// Hides secrets however deep they are: a session keeps whole structures.
fn hide_secrets(values: &mut Map<String, Value>) {
    for (key, value) in values {
        if names_a_secret(key) {
            *value = HIDDEN.into();
        } else {
            hide_secrets_within(value);
        }
    }
}

fn hide_secrets_within(value: &mut Value) {
    match value {
        Value::Object(values) => hide_secrets(values),
        Value::Array(values) => values.iter_mut().for_each(hide_secrets_within),
        _ => {}
    }
}

/// Adds the bar to an HTML page, and reads the Inertia page out of the response when it has one.
async fn read_page(
    response: Response,
    id: &str,
    config: &DebugbarConfig,
) -> laravel::Result<(Response, Option<InertiaPage>)> {
    let is_html = is_html_page(&response);
    let is_inertia_visit = response.headers().contains_key("x-inertia");

    if !is_html && !is_inertia_visit {
        return Ok((response, None));
    }

    let (mut parts, body) = response.into_http().into_parts();
    let mut body = to_bytes(body, usize::MAX).await?.to_vec();

    let inertia = if is_inertia_visit {
        serde_json::from_slice(&body).ok().and_then(|page| inertia_page(&page))
    } else {
        embedded_inertia_page(&body).and_then(|page| inertia_page(&page))
    };

    if is_html && !body.is_empty() {
        let position = find_last(&body, b"</body>").unwrap_or(body.len());
        body.splice(position..position, bar_script(id, config).into_bytes());
        parts.headers.remove(header::CONTENT_LENGTH);
    }

    let response = Response::from_http(axum::http::Response::from_parts(parts, Body::from(body)));

    Ok((response, inertia))
}

fn is_html_page(response: &Response) -> bool {
    let headers = response.headers();

    let is_html = headers
        .get(header::CONTENT_TYPE)
        .and_then(|value| value.to_str().ok())
        .is_some_and(|value| value.starts_with("text/html"));

    is_html && !headers.contains_key(header::CONTENT_ENCODING)
}

fn bar_script(id: &str, config: &DebugbarConfig) -> String {
    let root = config.local_path.clone().unwrap_or_else(|| {
        std::env::current_dir()
            .map(|directory| directory.display().to_string())
            .unwrap_or_default()
    });
    let build = if cfg!(debug_assertions) { "debug" } else { "release" };

    format!(
        r#"<script src="{}" data-request="{id}" data-editor="{}" data-root="{}" data-build="{build}" data-slow-query-ms="{}" defer></script>"#,
        laravel::url::vendor_asset("debugbar", "debugbar.js"),
        escaped(&config.editor),
        escaped(&root),
        config.slow_query_ms,
    )
}

fn escaped(text: &str) -> String {
    text.replace('&', "&amp;").replace('"', "&quot;").replace('<', "&lt;")
}

/// The page object of an Inertia response's first visit, which the HTML carries in a `data-page`
/// attribute or in a JSON script element.
fn embedded_inertia_page(html: &[u8]) -> Option<Value> {
    let html = std::str::from_utf8(html).ok()?;
    let after_marker = &html[html.find("data-page=\"")? + "data-page=\"".len()..];
    let attribute = &after_marker[..after_marker.find('"')?];

    if attribute.starts_with("{&quot;") {
        let json = attribute
            .replace("&quot;", "\"")
            .replace("&#039;", "'")
            .replace("&lt;", "<")
            .replace("&gt;", ">")
            .replace("&amp;", "&");

        return serde_json::from_str(&json).ok();
    }

    let after_tag = &after_marker[after_marker.find('>')? + 1..];

    serde_json::from_str(&after_tag[..after_tag.find("</script>")?]).ok()
}

fn inertia_page(page: &Value) -> Option<InertiaPage> {
    let mut props: Vec<InertiaProp> = page
        .get("props")?
        .as_object()?
        .iter()
        .map(|(name, value)| InertiaProp {
            name: name.clone(),
            kind: kind_of(value),
            bytes: value.to_string().len(),
        })
        .collect();
    props.sort_by_key(|prop| std::cmp::Reverse(prop.bytes));

    Some(InertiaPage {
        component: page.get("component")?.as_str()?.to_owned(),
        url: page.get("url").and_then(Value::as_str).unwrap_or_default().to_owned(),
        version: page.get("version").and_then(Value::as_str).map(ToOwned::to_owned),
        props,
    })
}

fn kind_of(value: &Value) -> String {
    match value {
        Value::Null => "null".to_owned(),
        Value::Bool(_) => "bool".to_owned(),
        Value::Number(_) => "number".to_owned(),
        Value::String(_) => "string".to_owned(),
        Value::Array(items) => format!("array of {}", items.len()),
        Value::Object(fields) => format!("object with {} fields", fields.len()),
    }
}

fn find_last(haystack: &[u8], needle: &[u8]) -> Option<usize> {
    haystack.windows(needle.len()).rposition(|window| window == needle)
}
