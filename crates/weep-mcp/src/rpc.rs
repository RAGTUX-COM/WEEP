//! JSON-RPC 2.0 as MCP speaks it: the handshake, `ping`, `tools/list` and
//! `tools/call`. A notification or a response from the client gets no
//! answer; a batch (an array) is answered as one.

use crate::tools::{self, Context};
use serde_json::{json, Map, Value};

/// The protocol versions this server speaks, newest first. A client asking
/// for another is answered with the newest (the client then decides).
pub const VERSIONS: &[&str] = &["2025-11-25", "2025-06-18", "2025-03-26", "2024-11-05"];

/// What the server tells an agent at the handshake.
pub const INSTRUCTIONS: &str = "WEEP's database tools for the workspace this server belongs to. \
Start with list_connections; then list_schemas, list_objects and describe_object to learn the \
schema before writing SQL; preview_table to look at rows; run_sql to run SQL, fetch_rows for \
more rows and export_result to write a result to a file. Each call may wait for the user's \
answer in WEEP's window, and the user's settings may deny it. Never ask for or pass a password: \
WEEP asks the user for one itself.";

pub const PARSE_ERROR: i64 = -32700;
pub const INVALID_REQUEST: i64 = -32600;
pub const METHOD_NOT_FOUND: i64 = -32601;
pub const INVALID_PARAMS: i64 = -32602;

fn error(id: Value, code: i64, message: &str) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "error": { "code": code, "message": message } })
}

fn result(id: Value, result: Value) -> Value {
    json!({ "jsonrpc": "2.0", "id": id, "result": result })
}

/// The answer to a body: `None` where nothing is to be answered (only
/// notifications and responses).
pub fn handle_body(cx: &Context, body: &[u8]) -> Option<Value> {
    let message: Value = match serde_json::from_slice(body) {
        Ok(message) => message,
        Err(e) => return Some(error(Value::Null, PARSE_ERROR, &format!("not JSON: {e}"))),
    };
    match message {
        Value::Array(batch) if batch.is_empty() => {
            Some(error(Value::Null, INVALID_REQUEST, "an empty batch"))
        }
        Value::Array(batch) => {
            let answers: Vec<Value> = batch.iter().filter_map(|m| handle(cx, m)).collect();
            (!answers.is_empty()).then_some(Value::Array(answers))
        }
        message => handle(cx, &message),
    }
}

/// The answer to one message.
pub fn handle(cx: &Context, message: &Value) -> Option<Value> {
    let Some(object) = message.as_object() else {
        return Some(error(
            Value::Null,
            INVALID_REQUEST,
            "not a JSON-RPC message",
        ));
    };
    let id = object.get("id").cloned();
    let Some(method) = object.get("method").and_then(Value::as_str) else {
        // A response to a request of ours (none are sent), or nonsense.
        return id
            .filter(|_| !object.contains_key("result") && !object.contains_key("error"))
            .map(|id| error(id, INVALID_REQUEST, "no method"));
    };
    // A notification (`notifications/initialized`, a cancel) is not
    // answered.
    let id = id?;
    let empty = Map::new();
    let params = object
        .get("params")
        .and_then(Value::as_object)
        .unwrap_or(&empty);
    Some(match method {
        "initialize" => {
            let asked = params.get("protocolVersion").and_then(Value::as_str);
            let version = asked
                .filter(|v| VERSIONS.contains(v))
                .unwrap_or(VERSIONS[0]);
            result(
                id,
                json!({
                    "protocolVersion": version,
                    "capabilities": { "tools": { "listChanged": false } },
                    "serverInfo": { "name": "weep", "title": "WEEP databases", "version": env!("CARGO_PKG_VERSION") },
                    "instructions": INSTRUCTIONS,
                }),
            )
        }
        "ping" => result(id, json!({})),
        "tools/list" => result(id, tools::list()),
        "tools/call" => {
            let Some(name) = params.get("name").and_then(Value::as_str) else {
                return Some(error(id, INVALID_PARAMS, "`name` is missing"));
            };
            let arguments = match params.get("arguments") {
                None | Some(Value::Null) => Map::new(),
                Some(Value::Object(arguments)) => arguments.clone(),
                Some(_) => return Some(error(id, INVALID_PARAMS, "`arguments` must be an object")),
            };
            if !tools::TOOLS.iter().any(|t| t.name == name) {
                return Some(error(id, INVALID_PARAMS, &format!("unknown tool `{name}`")));
            }
            let (text, is_error) = match tools::call(cx, name, &arguments) {
                Ok(value) => (
                    serde_json::to_string_pretty(&value).unwrap_or_default(),
                    false,
                ),
                Err(words) => (words, true),
            };
            result(
                id,
                json!({ "content": [{ "type": "text", "text": text }], "isError": is_error }),
            )
        }
        _ => error(id, METHOD_NOT_FOUND, &format!("no method `{method}`")),
    })
}
