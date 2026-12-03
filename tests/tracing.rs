//! Starting logging sets the process's tracing subscriber. Tests that run next to that can
//! reach a span before it is known to the subscriber, so this test has a binary of its own.

mod common;

use common::*;
use laravel::testing::prelude::*;
use serde_json::json;

#[laravel::test(app = create)]
async fn a_request_records_its_queries_spans_and_log_lines(app: Application) {
    let _logging = app.init_logging().expect("logging starts once in this test binary");

    let response = app.get("/work").await;
    response.assert_ok().assert_dont_see("debugbar.js");
    let id = response
        .header("x-debugbar-id")
        .expect("the response names its entry")
        .to_owned();

    let entry = app.get(format!("/_debugbar/requests/{id}")).await.assert_ok().json();

    assert_eq!(
        (&entry["method"], &entry["path"], &entry["status"]),
        (&json!("GET"), &json!("/work"), &json!(200))
    );
    assert_eq!(entry["queries"].as_array().map(Vec::len), Some(1));
    assert_eq!(entry["queries"][0]["sql"], "SELECT CAST(42 AS BIGINT)");
    assert_eq!(entry["queries"][0]["connection"], database().0);
    assert!(
        entry["queries"][0]["location"]
            .as_str()
            .is_some_and(|location| location.contains("tests/common/mod.rs"))
    );
    assert!(entry["logs"].as_array().is_some_and(|logs| {
        logs.iter()
            .any(|log| log["message"] == "Doing the work" && log["fields"]["step"] == "counting")
    }));

    let spans = entry["spans"].as_array().expect("the entry lists its spans");
    let report = spans
        .iter()
        .find(|span| span["name"] == "build_report")
        .expect("the application's own span is recorded");
    let query = spans
        .iter()
        .find(|span| span["kind"] == "db_query")
        .expect("the query's span is recorded");
    assert_eq!(report["fields"]["rows"], 1);
    assert_eq!(query["name"], "SELECT");
    assert_eq!(query["parent"], report["id"]);
    assert!(
        query["location"]
            .as_str()
            .is_some_and(|location| location.contains("tests/common/mod.rs")),
        "a query's span points at the application's code"
    );
    assert!(report["duration_ms"].as_f64() >= query["duration_ms"].as_f64());

    let job_runs_outside_a_request = SendReceipt { order_id: 7 }.dispatch().await;
    job_runs_outside_a_request.expect("the sync queue runs the job");
    let history = app.get("/_debugbar/requests").await.json();
    let job = history
        .as_array()
        .and_then(|entries| entries.iter().find(|entry| entry["kind"] == "job"))
        .expect("a job outside a request gets an entry of its own");
    assert_eq!(
        (&job["method"], &job["queries"], &job["logs"]),
        (&json!("JOB"), &json!(1), &json!(1))
    );
    assert!(job["path"].as_str().is_some_and(|name| name.contains("SendReceipt")));

    let response = app.get("/background").await;
    let id = response
        .header("x-debugbar-id")
        .expect("the response names its entry")
        .to_owned();
    tokio::time::sleep(std::time::Duration::from_millis(200)).await;
    let entry = app.get(format!("/_debugbar/requests/{id}")).await.json();
    assert!(
        entry["logs"]
            .as_array()
            .is_some_and(|logs| logs.iter().any(|log| log["message"] == "Finished after the response")),
        "a background task's log lines reach the request that started it"
    );
    assert!(
        entry["spans"]
            .as_array()
            .is_some_and(|spans| spans.iter().any(|span| span["name"] == "background"))
    );
}
