//! A Model Context Protocol endpoint, so a coding agent reads what the bar recorded instead of
//! guessing: `POST /_debugbar/mcp` speaks JSON-RPC over streamable HTTP, without sessions.

use laravel::container::Inject;
use laravel::prelude::*;
use serde_json::{Value, json};

use crate::entry::Kind;
use crate::store::Store;

const PROTOCOL_VERSION: &str = "2025-06-18";
const SECTIONS: [&str; 10] = [
    "insights",
    "queries",
    "spans",
    "logs",
    "messages",
    "exceptions",
    "route",
    "session",
    "inertia",
    "headers",
];

/// Answers one JSON-RPC message: `initialize`, `ping`, `tools/list`, or `tools/call`.
pub async fn store(store: Inject<Store>, request: Request) -> laravel::Result<Response> {
    if is_from_another_site(&request) {
        laravel::abort!(403);
    }

    let message: Value = request.json()?;
    let Some(id) = message.get("id").cloned() else {
        return Ok(StatusCode::ACCEPTED.into_response());
    };
    let params = message.get("params").cloned().unwrap_or_default();

    let outcome = match message.get("method").and_then(Value::as_str).unwrap_or_default() {
        "initialize" => Ok(json!({
            "protocolVersion": params.get("protocolVersion").and_then(Value::as_str).unwrap_or(PROTOCOL_VERSION),
            "capabilities": { "tools": {} },
            "serverInfo": { "name": "debugbar-for-laravel-rust", "version": env!("CARGO_PKG_VERSION") },
            "instructions": "Reads what the application's debug bar recorded for its recent requests, jobs, commands, \
                             and scheduled tasks. Start with list_entries or get_insights, then get_entry with only the \
                             sections you need.",
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tools() })),
        "tools/call" => call(&store, &params)
            .map(|result| json!({ "content": [{ "type": "text", "text": result.to_string() }], "isError": false })),
        _ => Err((-32601, "Method not found".to_owned())),
    };

    let reply = match outcome {
        Ok(result) => json!({ "jsonrpc": "2.0", "id": id, "result": result }),
        Err((code, message)) => json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } }),
    };

    Ok(Json(reply).into_response())
}

// A page on another site could otherwise read the bar through the visitor's browser...
fn is_from_another_site(request: &Request) -> bool {
    request
        .header("origin")
        .is_some_and(|origin| origin != request.origin())
}

fn tools() -> Value {
    json!([
        {
            "name": "list_entries",
            "description": "The most recent requests, jobs, commands, and scheduled tasks, newest first, with their \
                            status, duration, and counts of queries, exceptions, and insights.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "kind": { "type": "string", "enum": ["request", "job", "command", "scheduled_task"] },
                    "limit": { "type": "integer", "minimum": 1, "default": 20 },
                },
            },
        },
        {
            "name": "get_entry",
            "description": "One entry in detail. Name the sections to include, since queries and spans can be long.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "id": { "type": "string", "description": "An entry's ID, or `latest`." },
                    "sections": { "type": "array", "items": { "type": "string", "enum": SECTIONS } },
                },
                "required": ["id"],
            },
        },
        {
            "name": "get_insights",
            "description": "The problems the bar found in recent entries: N+1 and slow queries, code that blocked its \
                            thread, failed operations, and reported errors, each with its place in the code.",
            "inputSchema": {
                "type": "object",
                "properties": { "limit": { "type": "integer", "minimum": 1, "default": 20 } },
            },
        },
    ])
}

fn call(store: &Store, params: &Value) -> Result<Value, (i32, String)> {
    let arguments = params.get("arguments").cloned().unwrap_or_default();
    let limit = arguments
        .get("limit")
        .and_then(Value::as_u64)
        .map_or(20, |limit| usize::try_from(limit).unwrap_or(usize::MAX));

    match params.get("name").and_then(Value::as_str).unwrap_or_default() {
        "list_entries" => {
            let kind: Option<Kind> = arguments
                .get("kind")
                .and_then(|kind| serde_json::from_value(kind.clone()).ok());
            let entries: Vec<_> = store
                .summaries()
                .into_iter()
                .filter(|summary| kind.is_none_or(|kind| summary.kind == kind))
                .take(limit)
                .collect();

            Ok(json!(entries))
        }
        "get_entry" => {
            let id = arguments.get("id").and_then(Value::as_str).unwrap_or("latest");
            let entry = store
                .find(id)
                .ok_or_else(|| (-32602, format!("No entry has the ID `{id}`.")))?;
            let sections: Vec<&str> = arguments.get("sections").and_then(Value::as_array).map_or_else(
                || vec!["insights"],
                |names| names.iter().filter_map(Value::as_str).collect(),
            );

            Ok(sections_of(&json!(entry), &sections))
        }
        "get_insights" => {
            let found: Vec<Value> = store
                .summaries()
                .into_iter()
                .filter(|summary| summary.insights > 0 || summary.exceptions > 0)
                .take(limit)
                .filter_map(|summary| store.find(&summary.id))
                .map(|entry| {
                    json!({
                        "id": entry.id,
                        "kind": entry.kind,
                        "method": entry.method,
                        "path": entry.path,
                        "insights": entry.insights,
                        "exceptions": entry.exceptions,
                    })
                })
                .collect();

            Ok(json!(found))
        }
        other => Err((-32602, format!("No tool is named `{other}`."))),
    }
}

/// The entry's summary fields, plus the sections asked for.
fn sections_of(entry: &Value, sections: &[&str]) -> Value {
    let mut chosen = json!({});

    for field in [
        "id",
        "kind",
        "method",
        "path",
        "status",
        "started_at",
        "duration_ms",
        "profile",
    ] {
        chosen[field] = entry[field].clone();
    }
    for section in sections.iter().filter(|section| SECTIONS.contains(section)) {
        if *section == "headers" {
            chosen["request_headers"] = entry["request_headers"].clone();
            chosen["response_headers"] = entry["response_headers"].clone();
        } else {
            chosen[*section] = entry[*section].clone();
        }
    }

    chosen
}
