mod common;

use common::*;
use laravel::testing::prelude::*;
use serde_json::{Value, json};

#[laravel::test(app = create)]
async fn html_pages_get_the_debug_bar(app: Application) {
    let response = app.get("/page").await;

    response
        .assert_ok()
        .assert_see_html("<h1>Page</h1>")
        .assert_see_html("/vendor/debugbar/debugbar.js")
        .assert_see_html("</script></body>");
    assert!(response.header("x-debugbar-id").is_some());

    app.get("/vendor/debugbar/debugbar.js").await.assert_ok();
}

#[laravel::test(app = create)]
async fn a_request_records_its_route_profile_and_server_timing(app: Application) {
    let response = app.get("/users/7/repeated").await;
    assert!(
        response
            .header("server-timing")
            .is_some_and(|timing| timing.contains("db;dur=") && timing.contains("5 queries"))
    );

    let entry = entry_of(&app, "/users/7/repeated").await;

    assert_eq!(entry["kind"], "request");
    assert_eq!(entry["route"]["uri"], "/users/{user}/repeated");
    assert_eq!(entry["route"]["params"], json!([["user", "7"]]));
    assert!(
        entry["route"]["handler"]
            .as_str()
            .is_some_and(|handler| handler.contains("repeated"))
    );
    assert!(entry["profile"]["polls"].as_u64() >= Some(1));
    assert!(entry["profile"]["busy_ms"].as_f64() <= entry["duration_ms"].as_f64());
}

#[laravel::test(app = create)]
async fn the_same_query_in_a_loop_is_reported_as_n_plus_one(app: Application) {
    let entry = entry_of(&app, "/users/7/repeated").await;

    assert_eq!(kinds_of(&entry["insights"]), ["n_plus_one"]);
    assert!(
        entry["insights"][0]["location"]
            .as_str()
            .is_some_and(|location| location.contains("tests/common/mod.rs"))
    );
    assert_eq!(kinds_of(&entry_of(&app, "/work").await["insights"]), Vec::<&str>::new());
}

#[laravel::test(app = create)]
async fn code_that_holds_its_thread_is_reported_as_blocking(app: Application) {
    let entry = entry_of(&app, "/blocking").await;

    assert_eq!(kinds_of(&entry["insights"]), ["blocking"]);
    assert!(entry["profile"]["longest_poll_ms"].as_f64() >= Some(80.0));
}

#[laravel::test(app = create)]
async fn dumped_values_appear_as_messages(app: Application) {
    let entry = entry_of(&app, "/dumped").await;

    assert_eq!(
        (
            &entry["messages"][0]["label"],
            &entry["messages"][0]["value"],
            &entry["messages"][0]["type_name"]
        ),
        (&json!("40 + 2"), &json!("42"), &json!("i32"))
    );
    assert_eq!(entry["messages"][1]["label"], "cart");
    assert!(
        entry["messages"][1]["location"]
            .as_str()
            .is_some_and(|location| location.contains("tests/common/mod.rs"))
    );
}

#[laravel::test(app = create)]
async fn a_failed_request_records_its_error(app: Application) {
    let entry = entry_of(&app, "/failing").await;

    assert_eq!(entry["status"], 500);
    assert_eq!(entry["exceptions"][0]["message"], "the payment gateway timed out");
    assert!(
        entry["exceptions"][0]["location"]
            .as_str()
            .is_some_and(|location| location.contains("tests/common/mod.rs"))
    );
}

#[laravel::test(app = create)]
async fn the_session_is_recorded_without_its_secrets(app: Application) {
    let entry = entry_of(&app, "/remembered").await;

    assert_eq!(entry["session"]["cart"], 3);
    assert_eq!(entry["session"]["api_token"], "********");
    assert_eq!(entry["session"]["user"]["name"], "Anna");
    assert_eq!(entry["session"]["user"]["logins"][0]["password"], "********");
    assert_eq!(entry["session"]["user"]["logins"][0]["at"], 1);
}

#[laravel::test(app = create)]
async fn an_address_is_recorded_without_its_secrets(app: Application) {
    app.get("/reset/s3cret-token?signature=abc123&page=2&api_key=k3y")
        .header("referer", "http://localhost/mail?token=fr0m-mail&tab=1")
        .await;
    let entry = app.get("/_debugbar/requests/latest").await.assert_ok().json();
    let text = entry.to_string();

    assert_eq!(
        entry["path"],
        "/reset/********?signature=********&page=2&api_key=********"
    );
    assert_eq!(entry["route"]["params"][0][1], "********");
    assert!(text.contains("tab=1"));
    for secret in ["s3cret-token", "abc123", "k3y", "fr0m-mail"] {
        assert!(!text.contains(secret), "{secret} is recorded");
    }
}

#[laravel::test(app = create)]
async fn an_inertia_visit_records_its_page_and_props(app: Application) {
    let entry = entry_of(&app, "/inertia").await;

    assert_eq!(entry["inertia"]["component"], "Posts/Index");
    assert_eq!(
        entry["inertia"]["props"][0],
        json!({ "name": "posts", "kind": "array of 3", "bytes": 7 })
    );
    app.get("/inertia").await.assert_ok().assert_see("Posts/Index");
}

#[laravel::test(app = create)]
async fn agents_read_the_bar_over_mcp(app: Application) {
    app.get("/users/7/repeated").await;

    let call = |method: &str, params: Value| {
        app.post("/_debugbar/mcp")
            .json(json!({ "jsonrpc": "2.0", "id": 1, "method": method, "params": params }))
    };

    let initialized = call("initialize", json!({ "protocolVersion": "2025-06-18" }))
        .await
        .assert_ok()
        .json();
    assert_eq!(initialized["result"]["protocolVersion"], "2025-06-18");

    let tools = call("tools/list", json!({})).await.json();
    assert_eq!(tools["result"]["tools"].as_array().map(Vec::len), Some(3));

    let insights = call("tools/call", json!({ "name": "get_insights", "arguments": {} }))
        .await
        .json();
    let text = insights["result"]["content"][0]["text"]
        .as_str()
        .expect("the tool answers with text");
    assert!(text.contains("n_plus_one") && text.contains("/users/7/repeated"));

    let entry = call(
        "tools/call",
        json!({ "name": "get_entry", "arguments": { "id": "latest", "sections": ["queries"] } }),
    )
    .await
    .json();
    let entry: Value = serde_json::from_str(entry["result"]["content"][0]["text"].as_str().unwrap_or_default())
        .expect("the entry is JSON");
    assert_eq!(entry["queries"].as_array().map(Vec::len), Some(5));
    assert_eq!(entry["spans"], Value::Null);

    let unknown = call("resources/list", json!({})).await.json();
    assert_eq!(unknown["error"]["code"], -32601);

    app.post("/_debugbar/mcp")
        .header("origin", "https://evil.example")
        .json(json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }))
        .await
        .assert_not_found();
}

fn known_as_shop() -> Application {
    configure()
        .with_envs([
            ("APP_URL", "http://shop.test"),
            ("DEBUGBAR_HOSTS", "shop.internal, other.test"),
        ])
        .create()
}

#[laravel::test(app = known_as_shop)]
async fn the_records_are_only_read_under_the_application_s_own_names(app: Application) {
    app.get("/page").await.assert_ok();

    // A page that points its own name at this machine, and one that asks from its own site.
    app.get("/_debugbar/requests")
        .header("host", "attacker.example")
        .await
        .assert_not_found();
    app.get("/_debugbar/requests/latest")
        .header("host", "localhost.attacker.example:8000")
        .await
        .assert_not_found();
    app.get("/_debugbar/requests")
        .header("sec-fetch-site", "cross-site")
        .await
        .assert_not_found();
    app.get("/_debugbar/requests")
        .header("origin", "https://attacker.example")
        .await
        .assert_not_found();

    app.get("/_debugbar/requests")
        .header("host", "localhost:8000")
        .await
        .assert_ok();
    app.get("/_debugbar/requests")
        .header("host", "127.0.0.1:8000")
        .await
        .assert_ok();
    app.get("/_debugbar/requests")
        .header("host", "shop.test")
        .await
        .assert_ok();
    app.get("/_debugbar/requests")
        .header("host", "shop.internal:8000")
        .await
        .assert_ok();
}

#[laravel::test]
async fn entries_on_disk_outlive_the_application() {
    let directory = std::env::temp_dir().join(format!("debugbar-test-{}", std::process::id()));
    let stored_in = |directory: &std::path::Path| {
        configure()
            .with_envs([(
                "DEBUGBAR_STORAGE",
                directory.to_str().expect("the directory's path is UTF-8"),
            )])
            .create()
    };

    stored_in(&directory).get("/work").await.assert_ok();
    let history = stored_in(&directory)
        .get("/_debugbar/requests")
        .await
        .assert_ok()
        .json();

    assert_eq!(history.as_array().map(Vec::len), Some(1));
    assert_eq!(history[0]["path"], "/work");

    std::fs::remove_dir_all(directory).expect("the test's directory is removed");
}

#[laravel::test(app = create)]
async fn the_history_lists_requests_newest_first_without_its_own(app: Application) {
    app.get("/page").await;
    app.get("/work").await;
    app.get("/_debugbar/requests").await;

    let history = app.get("/_debugbar/requests").await.assert_ok().json();

    assert_eq!(history.as_array().map(Vec::len), Some(2));
    assert_eq!(
        (&history[0]["path"], &history[1]["path"]),
        (&json!("/work"), &json!("/page"))
    );
    assert_eq!(history[0]["queries"], 1);
}

#[laravel::test(app = create)]
async fn unknown_entries_are_not_found(app: Application) {
    app.get("/_debugbar/requests/missing").await.assert_not_found();
}

#[laravel::test]
async fn the_bar_is_off_without_debug_mode() {
    let app = configure().with_envs([("APP_DEBUG", "false")]).create();

    let response = app.get("/page").await;

    response.assert_ok().assert_dont_see("debugbar.js");
    assert_eq!(response.header("x-debugbar-id"), None);
    app.get("/_debugbar/requests").await.assert_not_found();
}
