//! A JSON schema the JSON server asks the client for (the web pack,
//! `docs/web/markup.md`). Left to itself the server fetches a schema's
//! `http:` or `https:` address; its row tells it to read `file:` alone
//! (`handledSchemaProtocols`), so every other address comes here as a
//! `vscode/content` request ([`crate::Event::Content`]) and WEEP decides
//! (rule 4 of admission: nothing goes to the network unless a `weep.` key
//! turns it on):
//!
//! - with `weep.json.schemaDownload.enable` on, it is fetched (one GET of
//!   the address, nothing of the file or the project in it) and kept in
//!   WEEP's cache folder; when the fetch fails, the kept copy answers;
//! - with the key off, a copy kept from an earlier fetch answers;
//! - else an address the server's row itself associates with a file name
//!   (`package.json`'s, `tsconfig.json`'s: WEEP's doing, not the user's)
//!   is answered with the empty schema, which accepts everything: no help
//!   and no complaint;
//! - else (a file's own `$schema`, an association the user wrote) the
//!   request is refused with the reason, which the server shows as a
//!   warning at the top of the file.
//!
//! The server keeps what it was answered until it restarts.

use serde_json::Value;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// How long a fetch may take. An estimate.
pub const TIMEOUT: Duration = Duration::from_secs(10);
/// The largest schema read. An estimate (the largest on SchemaStore are
/// well under a megabyte).
pub const MAX_BODY: u64 = 8 << 20;

/// What a refusal says when downloads are off.
pub const DOWNLOADS_OFF: &str =
    "schema downloads are off (weep.json.schemaDownload.enable turns them on)";

/// What a `vscode/content` request is answered with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Answer {
    /// The text.
    Text(String),
    /// An error with this message.
    Refused(String),
    /// Fetch it ([`fetch`], off the main thread) and answer with that.
    Fetch,
}

/// yaml-language-server's word for a schema it did not get, before the
/// schema's name in quotes and the reason. 1.23.0 says "No content." for
/// every reason; 1.25.0 and later say WEEP's own for an address it refused,
/// and still "No content." for a file.
const YAML_FAILED: &str = "Unable to load schema from '";
const YAML_NO_CONTENT: &str = "No content.";

/// The YAML pack: that server's errors for a schema it did not get, said
/// with WEEP's reason and as warnings: the file's `$schema` is at an
/// address and downloads are off, or it is no file the server may read
/// (`weep_toolchain::node::confined`). Every other diagnostic is as sent.
pub fn say_refusals(diagnostics: &mut [lsp_types::Diagnostic], config: &Value) {
    for d in diagnostics {
        let said = d
            .message
            .strip_prefix(YAML_FAILED)
            .and_then(|rest| rest.split_once("': "))
            .map(|(name, reason)| (name.to_string(), reason.starts_with(YAML_NO_CONTENT)));
        let Some((name, no_content)) = said else {
            continue;
        };
        let why = match (fetchable(&name), downloads_enabled(config)) {
            (true, false) => DOWNLOADS_OFF,
            (false, _) if no_content => "it is no file of this workspace that can be read",
            _ => continue,
        };
        d.message = format!("Schema '{name}' not loaded: {why}");
        d.severity = Some(lsp_types::DiagnosticSeverity::WARNING);
    }
}

/// The YAML pack: yaml-language-server 1.25.0 and later match a pattern of
/// its `schemas` against a file's whole address, where `**` enters no folder
/// whose name starts with a dot: in a workspace below one (`~/.config/app`,
/// a worktree in `.cache`) no pattern matches any file. So there each
/// pattern is given a second time with those folders of `root` named.
/// Older servers match by the first.
pub fn name_dot_folders(config: &mut Value, root: &Path) {
    // The YAML server's settings, as `servers::trusted` tells them.
    if config.get("schemaStore").is_none() {
        return;
    }
    let mut dotted = String::new();
    for part in root.components() {
        let std::path::Component::Normal(name) = part else {
            continue;
        };
        let name = name.to_string_lossy();
        if name.starts_with('.') {
            // `?`: any one char, for what a pattern has a meaning for.
            dotted.extend(name.chars().map(|c| match c {
                '*' | '?' | '[' | ']' | '{' | '}' | '(' | ')' | '!' | '+' | '@' | '|' | '\\'
                | '"' | '\'' | '^' | '$' | '#' => '?',
                c => c,
            }));
            dotted.push_str("/**/");
        }
    }
    let Some(Value::Object(schemas)) = config.get_mut("schemas").filter(|_| !dotted.is_empty())
    else {
        return;
    };
    for patterns in schemas.values_mut() {
        let mut all = match patterns {
            Value::String(one) => vec![Value::String(one.clone())],
            Value::Array(list) => list.clone(),
            _ => continue,
        };
        let named: Vec<Value> = all
            .iter()
            .filter_map(Value::as_str)
            .map(|p| {
                let (not, p) = p.strip_prefix('!').map_or(("", p), |p| ("!", p));
                format!("{not}{dotted}{}", p.trim_start_matches('/')).into()
            })
            .collect();
        all.extend(named);
        *patterns = Value::Array(all);
    }
}

/// Whether the server's settings (its own section's tree) turn schema
/// downloads on: `schemaDownload.enable`, VS Code's key.
pub fn downloads_enabled(config: &Value) -> bool {
    config
        .pointer("/schemaDownload/enable")
        .and_then(Value::as_bool)
        .unwrap_or(false)
}

/// The addresses a row's default settings associate with file names
/// (`schemas[].url` of `weep_lang::Server::defaults`).
pub fn associated(defaults: &str) -> Vec<String> {
    let defaults: Value = serde_json::from_str(defaults).unwrap_or(Value::Null);
    let schemas = defaults.get("schemas").and_then(Value::as_array);
    schemas
        .into_iter()
        .flatten()
        .filter_map(|s| s.get("url").and_then(Value::as_str))
        .map(str::to_string)
        .collect()
}

/// The file a schema fetched from `url` is kept in, under `cache`: the
/// address with every char a file name may not hold set to `_`, and a
/// hash of the whole of it, so two addresses never share a file.
pub fn cache_file(cache: &Path, url: &str) -> PathBuf {
    let mut hash: u64 = 0xcbf2_9ce4_8422_2325;
    for byte in url.bytes() {
        hash ^= u64::from(byte);
        hash = hash.wrapping_mul(0x0000_0100_0000_01b3);
    }
    let rest = url.split_once("://").map_or(url, |(_, rest)| rest);
    let name: String = rest
        .chars()
        .take(120)
        .map(|c| match c {
            c if c.is_ascii_alphanumeric() || c == '.' || c == '-' => c,
            _ => '_',
        })
        .collect();
    cache.join(format!("{name}-{hash:016x}.json"))
}

/// Whether WEEP fetches `url` at all: `http:` and `https:` alone.
fn fetchable(url: &str) -> bool {
    url.starts_with("https://") || url.starts_with("http://")
}

/// What to answer a request for `url`, without touching the network.
/// `config` is the asking server's own settings tree, `defaults` its
/// row's default settings, `cache` WEEP's folder for fetched schemas.
pub fn decide(url: &str, config: &Value, defaults: &str, cache: Option<&Path>) -> Answer {
    if !fetchable(url) {
        let scheme = url.split(':').next().unwrap_or_default();
        return Answer::Refused(format!("WEEP reads no schema from a {scheme}: address"));
    }
    if downloads_enabled(config) {
        return Answer::Fetch;
    }
    if let Some(kept) = cache.and_then(|c| std::fs::read_to_string(cache_file(c, url)).ok()) {
        return Answer::Text(kept);
    }
    if associated(defaults).iter().any(|a| a == url) {
        return Answer::Text("{}".into());
    }
    Answer::Refused(DOWNLOADS_OFF.into())
}

/// Fetches `url` and keeps it under `cache`. On a failure the copy kept
/// from an earlier fetch answers, else the failure's words. Blocks: call
/// it off the main thread. Only what parses as JSON is kept or returned.
pub fn fetch(url: &str, cache: Option<&Path>) -> Result<String, String> {
    let kept = || cache.and_then(|c| std::fs::read_to_string(cache_file(c, url)).ok());
    match get(url) {
        Ok(text) => {
            if let Some(cache) = cache {
                let file = cache_file(cache, url);
                // A cache that cannot be written is no failure of the fetch.
                let _ = std::fs::create_dir_all(cache).and_then(|()| std::fs::write(file, &text));
            }
            Ok(text)
        }
        Err(e) => kept().ok_or(e),
    }
}

fn get(url: &str) -> Result<String, String> {
    if !fetchable(url) {
        return Err("not an http address".into());
    }
    let agent: ureq::Agent = ureq::Agent::config_builder()
        .timeout_global(Some(TIMEOUT))
        .http_status_as_error(false)
        .user_agent(concat!("weep/", env!("CARGO_PKG_VERSION")))
        .build()
        .into();
    let mut response = agent
        .get(url)
        .header("Accept", "application/schema+json, application/json")
        .call()
        .map_err(|e| e.to_string())?;
    let status = response.status().as_u16();
    if !(200..300).contains(&status) {
        return Err(format!("the server answered {status}"));
    }
    let text = response
        .body_mut()
        .with_config()
        .limit(MAX_BODY)
        .read_to_string()
        .map_err(|e| e.to_string())?;
    if serde_json::from_str::<Value>(&text).is_err() {
        return Err("the answer is not JSON".into());
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::io::{Read, Write};

    const PACKAGE: &str = "https://json.schemastore.org/package.json";

    fn json_row() -> &'static weep_lang::Server {
        weep_lang::server("json").unwrap()
    }

    /// yaml-language-server's words for a schema it did not get.
    #[test]
    fn a_refused_schema_is_said_with_the_reason() {
        let error = |message: &str| lsp_types::Diagnostic {
            message: message.into(),
            severity: Some(lsp_types::DiagnosticSeverity::ERROR),
            ..Default::default()
        };
        let said = |message: &str, on: bool| {
            let mut found = [error(message)];
            say_refusals(&mut found, &json!({"schemaDownload": {"enable": on}}));
            let [d] = found;
            (
                d.message,
                d.severity == Some(lsp_types::DiagnosticSeverity::WARNING),
            )
        };
        let remote = "Unable to load schema from 'https://x.invalid/a.json': No content.";
        let (message, warning) = said(remote, false);
        assert!(warning && message.contains("weep.json.schemaDownload.enable"));
        // The server's words since 1.25.0, WEEP's reason in them.
        let newer =
            format!("Unable to load schema from 'https://x.invalid/a.json': {DOWNLOADS_OFF}.");
        assert_eq!(said(&newer, false), (message, true));
        // With downloads on the fetch failed: the server's own words.
        assert_eq!(said(remote, true), (remote.into(), false));
        let local = "Unable to load schema from '/etc/passwd': No content.";
        for on in [false, true] {
            let (message, warning) = said(local, on);
            assert!(warning && message.starts_with("Schema '/etc/passwd' not loaded"));
        }
        assert_eq!(
            said("Value is not accepted.", false).0,
            "Value is not accepted."
        );
    }

    #[test]
    fn a_dot_folder_above_the_workspace_is_named_in_the_patterns() {
        let given = json!({"schemaStore": {"enable": false},
            "schemas": {"./a.json": "*.yaml", "./b.json": ["/k8s/*.yml", "!x.yml"]}});
        let made = |root: &str| {
            let mut config = given.clone();
            name_dot_folders(&mut config, Path::new(root));
            config["schemas"].clone()
        };
        assert_eq!(made("/home/me/work"), given["schemas"]);
        assert_eq!(
            made("/home/me/.cache/w/.a+b/ws"),
            json!({
                "./a.json": ["*.yaml", ".cache/**/.a?b/**/*.yaml"],
                "./b.json": ["/k8s/*.yml", "!x.yml",
                    ".cache/**/.a?b/**/k8s/*.yml", "!.cache/**/.a?b/**/x.yml"],
            })
        );
        // The JSON server's, a list, is not touched.
        let mut other = json!({"schemas": [{"url": "x", "fileMatch": ["*.json"]}]});
        let before = other.clone();
        name_dot_folders(&mut other, Path::new("/home/me/.cache"));
        assert_eq!(other, before);
    }

    #[test]
    fn nothing_is_fetched_unless_the_key_is_on() {
        let row = json_row();
        let off = crate::servers::config(row, &Default::default());
        assert!(!downloads_enabled(&off));
        // WEEP's own association: the empty schema, no complaint.
        assert!(associated(row.defaults).contains(&PACKAGE.to_string()));
        assert_eq!(
            decide(PACKAGE, &off, row.defaults, None),
            Answer::Text("{}".into())
        );
        // A schema the file itself names: refused, with the key's name.
        let own = "https://example.org/own.schema.json";
        assert_eq!(
            decide(own, &off, row.defaults, None),
            Answer::Refused(DOWNLOADS_OFF.into())
        );
        assert!(DOWNLOADS_OFF.contains("weep.json.schemaDownload.enable"));
        // The user's key turns it on, for both.
        let mut settings = serde_json::Map::new();
        settings.insert("weep.json.schemaDownload.enable".into(), json!(true));
        let on = crate::servers::config(row, &settings);
        assert!(downloads_enabled(&on));
        assert_eq!(decide(PACKAGE, &on, row.defaults, None), Answer::Fetch);
        assert_eq!(decide(own, &on, row.defaults, None), Answer::Fetch);
        // No other scheme is read, whatever the key says.
        for url in [
            "ftp://example.org/a.json",
            "vscode://schemas/x",
            "javascript:1",
        ] {
            assert!(
                matches!(decide(url, &on, row.defaults, None), Answer::Refused(_)),
                "{url}"
            );
        }
    }

    #[test]
    fn a_schema_fetched_once_answers_without_the_network() {
        let dir = tempfile::tempdir().unwrap();
        let row = json_row();
        let off = crate::servers::config(row, &Default::default());
        let own = "https://example.org/a/own.schema.json?v=1";
        let file = cache_file(dir.path(), own);
        assert_eq!(file.parent(), Some(dir.path()));
        let name = file.file_name().unwrap().to_str().unwrap().to_string();
        assert!(name.starts_with("example.org_a_own.schema.json_v_1-") && name.ends_with(".json"));
        // Two addresses never share a file, however alike they are made.
        assert_ne!(
            file,
            cache_file(dir.path(), "https://example.org/a/own.schema.json?v_1")
        );
        std::fs::write(&file, "{\"type\": \"object\"}").unwrap();
        assert_eq!(
            decide(own, &off, row.defaults, Some(dir.path())),
            Answer::Text("{\"type\": \"object\"}".into())
        );
        // And a kept copy of an associated one is used before the empty schema.
        std::fs::write(cache_file(dir.path(), PACKAGE), "{\"title\": \"p\"}").unwrap();
        assert_eq!(
            decide(PACKAGE, &off, row.defaults, Some(dir.path())),
            Answer::Text("{\"title\": \"p\"}".into())
        );
    }

    /// A one-request HTTP server on this machine, answering `body`.
    fn serve(status: &'static str, body: &'static str) -> String {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let port = listener.local_addr().unwrap().port();
        std::thread::spawn(move || {
            if let Ok((mut stream, _)) = listener.accept() {
                let mut request = [0u8; 2048];
                let _ = stream.read(&mut request);
                let _ = write!(
                    stream,
                    "HTTP/1.1 {status}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                    body.len()
                );
            }
        });
        format!("http://127.0.0.1:{port}/schema.json")
    }

    #[test]
    fn a_fetch_is_kept_and_a_failed_one_falls_back_on_the_kept_copy() {
        let dir = tempfile::tempdir().unwrap();
        let cache = dir.path().join("schemas");
        let url = serve("200 OK", "{\"title\": \"fetched\"}");
        assert_eq!(
            fetch(&url, Some(&cache)).as_deref(),
            Ok("{\"title\": \"fetched\"}")
        );
        assert_eq!(
            std::fs::read_to_string(cache_file(&cache, &url)).unwrap(),
            "{\"title\": \"fetched\"}"
        );
        // Nothing listens there any more: the kept copy answers.
        assert_eq!(
            fetch(&url, Some(&cache)).as_deref(),
            Ok("{\"title\": \"fetched\"}")
        );
        // Without a copy, the failure's words; neither is kept.
        let missing = serve("404 Not Found", "{}");
        assert_eq!(
            fetch(&missing, Some(&cache)),
            Err("the server answered 404".into())
        );
        let page = serve("200 OK", "<html>not a schema</html>");
        assert_eq!(
            fetch(&page, Some(&cache)),
            Err("the answer is not JSON".into())
        );
        assert!(!cache_file(&cache, &missing).exists() && !cache_file(&cache, &page).exists());
        assert!(fetch("file:///etc/passwd", None).is_err());
    }
}
