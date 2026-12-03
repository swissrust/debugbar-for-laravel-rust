//! The application the tests run against, shared by the test binaries.
#![allow(dead_code, unused_imports)]

use debugbar::DebugbarServiceProvider;
use laravel::config::database::{ConnectionConfig, Database};
use laravel::db;
use laravel::foundation::ApplicationBuilder;
use laravel::http::Json;
use laravel::queue::{Queueable, job};
use laravel::session::Session;
use laravel::task;
use laravel::testing::prelude::*;
use serde_json::{Value, json};
use tracing::Instrument;

/// The database the tests run against: in-memory SQLite, or the server that `DEBUGBAR_TEST_DATABASE_URL` names,
/// such as `postgres://postgres@127.0.0.1/debugbar_test`.
pub fn database() -> (&'static str, String) {
    match std::env::var("DEBUGBAR_TEST_DATABASE_URL") {
        Ok(url) if url.starts_with("postgres") => ("postgres", url),
        Ok(url) if url.starts_with("mysql") => ("mysql", url),
        _ => ("sqlite", "sqlite::memory:".to_owned()),
    }
}

pub fn configure() -> ApplicationBuilder {
    let (connection, url) = database();

    Application::configure()
        .for_testing(env!("CARGO_MANIFEST_DIR"))
        .with_envs([("APP_DEBUG", "true"), ("DB_CONNECTION", connection)])
        .with_config(move |config, _| {
            config
                .section_mut::<Database>()
                .add_connection(connection, ConnectionConfig::new(url));
        })
        .with_providers(|providers| {
            providers.add(DebugbarServiceProvider);
        })
        .with_routing(|routing, _| {
            routing.web(|route| {
                route.get("/page", async || {
                    laravel::http::Response::new("<html><body><h1>Page</h1></body></html>")
                        .with_header("content-type", "text/html; charset=utf-8")
                });
                route.get("/work", work);
                route.get("/reset/{token}", async || "reset");
                route.get("/users/{user}/repeated", repeated);
                route.get("/blocking", blocking);
                route.get("/dumped", dumped);
                route.get("/failing", failing);
                route.get("/remembered", remembered);
                route.get("/inertia", inertia_visit);
                route.get("/background", background);
            });
        })
}

pub fn create() -> Application {
    configure().create()
}

pub async fn work() -> laravel::Result<Json<i64>> {
    tracing::info!(step = "counting", "Doing the work");

    let answer = async { db::query!("SELECT CAST(42 AS BIGINT)").scalar::<i64>().await }
        .instrument(tracing::info_span!("build_report", rows = 1))
        .await?
        .unwrap_or_default();

    Ok(Json(answer))
}

pub async fn repeated() -> laravel::Result<&'static str> {
    for _ in 0..5 {
        db::query!("SELECT CAST(1 AS BIGINT)").scalar::<i64>().await?;
    }

    Ok("done")
}

pub async fn blocking() -> &'static str {
    std::thread::sleep(std::time::Duration::from_millis(80));

    "done"
}

pub async fn dumped() -> &'static str {
    let total = debugbar::dump!(40 + 2);
    debugbar::message("cart", ("total", total));

    "done"
}

pub async fn failing() -> laravel::Result<&'static str> {
    Err(laravel::Error::msg("the payment gateway timed out"))
}

pub async fn remembered(session: Session) -> &'static str {
    session.put("cart", 3);
    session.put("api_token", "secret-value");
    session.put(
        "user",
        serde_json::json!({ "name": "Anna", "logins": [{ "password": "hunter2", "at": 1 }] }),
    );

    "done"
}

pub async fn inertia_visit() -> laravel::http::Response {
    let page = json!({ "component": "Posts/Index", "url": "/inertia", "version": "1", "props": { "posts": [1, 2, 3], "title": "Posts" } });

    laravel::http::Response::new(page.to_string())
        .with_header("content-type", "application/json")
        .with_header("x-inertia", "true")
}

pub async fn background() -> laravel::Result<&'static str> {
    task::background(async {
        tokio::time::sleep(std::time::Duration::from_millis(30)).await;
        tracing::info!("Finished after the response");

        Ok(())
    })?;

    Ok("done")
}

#[derive(Queueable)]
pub struct SendReceipt {
    pub order_id: i64,
}

#[job]
impl SendReceipt {
    async fn handle(self) -> laravel::Result<()> {
        tracing::info!(order = self.order_id, "Sending the receipt");
        db::query!("SELECT CAST(7 AS BIGINT)").scalar::<i64>().await?;

        Ok(())
    }
}

pub async fn entry_of(app: &Application, path: &str) -> Value {
    let response = app.get(path).await;
    let id = response
        .header("x-debugbar-id")
        .expect("the response names its entry")
        .to_owned();

    app.get(format!("/_debugbar/requests/{id}")).await.assert_ok().json()
}

pub fn kinds_of(insights: &Value) -> Vec<&str> {
    insights
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|insight| insight["kind"].as_str())
        .collect()
}
