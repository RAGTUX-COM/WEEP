//! A client's configuration: the project `.mcp.json` that Claude Code (and
//! other agents that read that file) take the server from. It names the
//! server through the environment variables WEEP gives its own terminals,
//! so neither the port nor the token is ever in a file.

use crate::server::{TOKEN_VAR, URL_VAR};
use serde_json::{json, Map, Value};

/// The file's name, in the workspace's root.
pub const FILE: &str = ".mcp.json";

/// The server's name in it.
pub const NAME: &str = "weep-database";

/// The server's entry: Streamable HTTP, its URL and token read from the
/// environment when the agent starts.
pub fn entry() -> Value {
    json!({
        "type": "http",
        "url": format!("${{{URL_VAR}}}"),
        "headers": { "Authorization": format!("Bearer ${{{TOKEN_VAR}}}") },
    })
}

/// The file's text with WEEP's entry set: `existing` (the file's text, if
/// there is one) keeps everything else. A file that is not a JSON object
/// is not written over.
pub fn with_entry(existing: Option<&str>) -> Result<String, String> {
    let mut root = match existing.map(str::trim).filter(|t| !t.is_empty()) {
        None => Map::new(),
        Some(text) => match serde_json::from_str::<Value>(text) {
            Ok(Value::Object(root)) => root,
            Ok(_) => return Err(format!("{FILE} is not a JSON object")),
            Err(e) => return Err(format!("{FILE} does not parse: {e}")),
        },
    };
    let servers = root
        .entry("mcpServers")
        .or_insert_with(|| Value::Object(Map::new()));
    let Value::Object(servers) = servers else {
        return Err(format!("`mcpServers` in {FILE} is not an object"));
    };
    servers.insert(NAME.to_string(), entry());
    let mut text = serde_json::to_string_pretty(&Value::Object(root)).unwrap_or_default();
    text.push('\n');
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_file_has_no_secret() {
        let text = with_entry(None).unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        let entry = &value["mcpServers"][NAME];
        assert_eq!(entry["url"], "${WEEP_MCP_URL}");
        assert_eq!(
            entry["headers"]["Authorization"],
            "Bearer ${WEEP_MCP_TOKEN}"
        );
        assert!(!text.contains("127.0.0.1"));
    }

    #[test]
    fn other_servers_stay() {
        let text = with_entry(Some(
            r#"{"mcpServers": {"other": {"command": "x"}, "weep-database": {"url": "old"}}, "z": 1}"#,
        ))
        .unwrap();
        let value: Value = serde_json::from_str(&text).unwrap();
        assert_eq!(value["mcpServers"]["other"]["command"], "x");
        assert_eq!(value["mcpServers"][NAME]["url"], "${WEEP_MCP_URL}");
        assert_eq!(value["z"], 1);
        assert!(with_entry(Some("[1]")).is_err());
        assert!(with_entry(Some("{nope")).is_err());
        assert!(with_entry(Some(r#"{"mcpServers": 3}"#)).is_err());
    }
}
