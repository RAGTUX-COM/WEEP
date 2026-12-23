//! A real MCP exchange over HTTP on loopback: the handshake, the tools'
//! list and calls on a SQLite file, through a host over `weep_db::Session`
//! (the app's host is the store; the server and the tools are the same).

use serde_json::{json, Value};
use std::collections::HashMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpStream;
use std::path::PathBuf;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use weep_db::session::{Credentials, Event, Open, Worker};
use weep_db::{Catalog, Connections, Files, Outcome, ResultSet, ServerInfo, Session};
use weep_mcp::host::{agent_id, target_words};
use weep_mcp::{Answer, Ask, ConnectionSummary, Host, Mode, Permissions, Server, Tested};

/// A host over `weep_db::Worker`s, as the app's store is.
struct SessionHost {
    root: PathBuf,
    /// WEEP's config folder, where the query history is kept.
    config: PathBuf,
    workers: Mutex<HashMap<String, Worker>>,
    answer: Mutex<Answer>,
    asked: Mutex<Vec<Ask>>,
    written: Mutex<Vec<String>>,
    /// The password a connect is given, as the app's store gives the
    /// keyring's.
    password: Mutex<Option<String>>,
}

const WAIT: Duration = Duration::from_secs(20);

/// The event `wanted` picks out of a worker's, waiting for it.
fn wait_for<T>(worker: &mut Worker, wanted: impl Fn(Event) -> Option<T>) -> T {
    loop {
        let event = worker.wait(WAIT).expect("the worker answers");
        if let Some(found) = wanted(event) {
            return found;
        }
    }
}

impl SessionHost {
    fn new(root: PathBuf, config: PathBuf) -> SessionHost {
        SessionHost {
            root,
            config,
            workers: Mutex::new(HashMap::new()),
            answer: Mutex::new(Answer::Allow),
            asked: Mutex::new(Vec::new()),
            written: Mutex::new(Vec::new()),
            password: Mutex::new(None),
        }
    }

    /// A worker on the connection, open.
    fn open(&self, id: &str) -> Result<(Worker, ServerInfo), weep_db::Error> {
        let connections =
            Connections::load(&Files::workspace(&self.root)).map_err(weep_db::Error::new)?;
        let row = connections
            .get(id)
            .ok_or_else(|| weep_db::Error::new("no such connection"))?;
        let target = row
            .target(&self.root, connections.local(id))
            .map_err(weep_db::Error::new)?;
        let mut worker = Worker::spawn(
            Open {
                driver: row.driver.clone(),
                target,
                options: row.options.clone(),
                auth: Default::default(),
                password: self.password.lock().unwrap().clone(),
                ssh_secret: None,
                home: Some(self.root.clone()),
            },
            || {},
        );
        let opened = wait_for(&mut worker, |e| match e {
            Event::Opened(result) => Some(result),
            _ => None,
        });
        opened.map(|(info, _)| (worker, info))
    }

    fn with<T>(
        &self,
        id: &str,
        f: impl FnOnce(&mut Worker) -> Result<T, weep_db::Error>,
    ) -> Result<T, weep_db::Error> {
        let mut workers = self.workers.lock().unwrap();
        if !workers.contains_key(id) {
            let (worker, _) = self.open(id)?;
            workers.insert(id.to_string(), worker);
        }
        f(workers.get_mut(id).unwrap())
    }
}

impl Host for SessionHost {
    fn root(&self) -> PathBuf {
        self.root.clone()
    }

    fn connections(&self) -> Vec<ConnectionSummary> {
        let connections = Connections::load(&Files::workspace(&self.root)).unwrap_or_default();
        let open = self.workers.lock().unwrap();
        connections
            .shared
            .connections
            .iter()
            .map(|c| ConnectionSummary {
                id: agent_id(false, c.key()),
                name: c.name.clone(),
                driver: c.driver.clone(),
                scope: "workspace",
                target: target_words(c),
                read_only: c.options.read_only,
                state: if open.contains_key(c.key()) {
                    "connected".into()
                } else {
                    "disconnected".into()
                },
                server: None,
            })
            .collect()
    }

    fn test(&self, id: &str) -> Result<Tested, String> {
        let start = Instant::now();
        let (worker, info) = self.open(id).map_err(|e| e.to_string())?;
        worker.close();
        Ok(Tested {
            server: format!("{} {}", info.product, info.version),
            took: start.elapsed(),
        })
    }

    fn catalog(&self, id: &str, schema: Option<&str>) -> Result<Catalog, String> {
        let schemas: Vec<String> = schema.into_iter().map(str::to_string).collect();
        self.with(id, |w| {
            let asked = w.introspect(&schemas);
            wait_for(w, |e| match e {
                Event::Introspected { id, result, .. } if id == asked => Some(result),
                _ => None,
            })
        })
        .map_err(|e| e.to_string())
    }

    fn run(&self, id: &str, key: u64, sql: &str, limit: usize) -> Result<Outcome, weep_db::Error> {
        self.with(id, |w| {
            let asked = w.run_kept(key, sql, limit);
            wait_for(w, |e| match e {
                Event::Ran { id, result, .. } if id == asked => Some(result),
                _ => None,
            })
        })
    }

    fn fetch(
        &self,
        id: &str,
        key: u64,
        from: usize,
        limit: usize,
    ) -> Result<ResultSet, weep_db::Error> {
        self.with(id, |w| {
            let asked = w.fetch(key, from, limit);
            wait_for(w, |e| match e {
                Event::Fetched { id, result, .. } if id == asked => Some(result),
                _ => None,
            })
        })
    }

    fn cancel(&self, id: &str) -> bool {
        match self.workers.lock().unwrap().get(id) {
            Some(worker) => {
                worker.cancel();
                true
            }
            None => false,
        }
    }

    fn discard(&self, id: &str, key: u64) {
        if let Some(worker) = self.workers.lock().unwrap().get(id) {
            worker.discard(key);
        }
    }

    fn ask(&self, ask: &Ask, _timeout: Duration) -> Answer {
        self.asked.lock().unwrap().push(ask.clone());
        *self.answer.lock().unwrap()
    }

    fn connections_written(&self, note: &str) {
        self.written.lock().unwrap().push(note.to_string());
    }

    fn history(
        &self,
        id: &str,
        query: &weep_db::history::Query,
    ) -> Result<Vec<weep_db::history::Record>, String> {
        Ok(weep_db::history::recent(
            &self.config,
            &self.root,
            id,
            query,
        ))
    }

    fn import(
        &self,
        id: &str,
        job: weep_db::import::Job,
    ) -> Result<weep_db::import::Imported, String> {
        let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
        self.with(id, |w| {
            let asked = w.import(job, cancel);
            Ok(wait_for(w, |e| match e {
                Event::Imported { id, result, .. } if id == asked => Some(result),
                _ => None,
            }))
        })
        .map_err(|e| e.to_string())?
        .map_err(|failed| failed.words())
    }
}

/// One request on a connection of its own: the status, the headers and
/// the body.
fn send(
    port: u16,
    method: &str,
    path: &str,
    headers: &[(&str, &str)],
    body: &str,
) -> (u16, String, String) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).unwrap();
    let mut text = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nAccept: application/json, text/event-stream\r\nContent-Length: {}\r\nConnection: close\r\n",
        body.len()
    );
    for (name, value) in headers {
        text.push_str(&format!("{name}: {value}\r\n"));
    }
    text.push_str("\r\n");
    text.push_str(body);
    stream.write_all(text.as_bytes()).unwrap();
    let mut reader = BufReader::new(stream);
    let mut status_line = String::new();
    reader.read_line(&mut status_line).unwrap();
    let status: u16 = status_line.split(' ').nth(1).unwrap().parse().unwrap();
    let mut head = String::new();
    let mut length = 0;
    loop {
        let mut line = String::new();
        reader.read_line(&mut line).unwrap();
        if line.trim().is_empty() {
            break;
        }
        if let Some(v) = line.to_ascii_lowercase().strip_prefix("content-length:") {
            length = v.trim().parse().unwrap();
        }
        head.push_str(&line);
    }
    let mut body = vec![0; length];
    reader.read_exact(&mut body).unwrap();
    (status, head, String::from_utf8(body).unwrap())
}

struct Fixture {
    _dir: tempfile::TempDir,
    host: Arc<SessionHost>,
    server: Server,
    path: String,
    next: u64,
}

impl Fixture {
    fn new() -> Fixture {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("ws");
        let config = dir.path().join("config");
        std::fs::create_dir_all(&root).unwrap();
        let db = root.join("shop.db");
        let conn = rusqlite_setup(&db);
        drop(conn);
        std::fs::create_dir_all(root.join(".weep")).unwrap();
        std::fs::write(
            root.join(".weep/connections.json"),
            r#"{"connections": [{"id": "shop", "name": "Shop", "driver": "sqlite", "file": "shop.db"}]}"#,
        )
        .unwrap();
        let host = Arc::new(SessionHost::new(root, config));
        let server = Server::start(Permissions::default()).unwrap();
        let key = server.register(host.clone()).unwrap();
        let path = format!("/mcp/{key}");
        Fixture {
            _dir: dir,
            host,
            server,
            path,
            next: 0,
        }
    }

    fn post(&mut self, message: Value) -> (u16, Value) {
        let auth = format!("Bearer {}", self.server.token());
        let (status, _, body) = send(
            self.server.port(),
            "POST",
            &self.path,
            &[
                ("Authorization", &auth),
                ("MCP-Protocol-Version", "2025-06-18"),
            ],
            &message.to_string(),
        );
        let value = if body.is_empty() {
            Value::Null
        } else {
            serde_json::from_str(&body).unwrap()
        };
        (status, value)
    }

    fn request(&mut self, method: &str, params: Value) -> Value {
        self.next += 1;
        let (status, answer) = self
            .post(json!({ "jsonrpc": "2.0", "id": self.next, "method": method, "params": params }));
        assert_eq!(status, 200, "{answer}");
        assert_eq!(answer["id"], self.next);
        answer
    }

    /// A tool's answer: its JSON (or its error's words) and whether it is an
    /// error.
    fn call(&mut self, name: &str, arguments: Value) -> (Value, bool) {
        let answer = self.request(
            "tools/call",
            json!({ "name": name, "arguments": arguments }),
        );
        let result = &answer["result"];
        let text = result["content"][0]["text"].as_str().unwrap().to_string();
        let error = result["isError"].as_bool().unwrap();
        let value = serde_json::from_str(&text).unwrap_or(Value::String(text));
        (value, error)
    }
}

/// The database: a table with a key, an index and 250 rows, a view.
fn rusqlite_setup(path: &std::path::Path) -> Session {
    let mut session = Session::open(
        &weep_db::Driver::Sqlite,
        &weep_db::Target::File(path.to_path_buf()),
        &weep_db::Options::default(),
        &Credentials::default(),
    )
    .unwrap();
    for sql in [
        "CREATE TABLE customers (id INTEGER PRIMARY KEY, name TEXT NOT NULL, note TEXT)",
        "CREATE INDEX customers_name ON customers (name)",
        "CREATE VIEW named AS SELECT name FROM customers",
        "WITH RECURSIVE n(i) AS (SELECT 1 UNION ALL SELECT i + 1 FROM n WHERE i < 250) INSERT INTO customers (id, name, note) SELECT i, 'c' || i, CASE WHEN i = 1 THEN '' END FROM n",
    ] {
        session.run(sql, 10).unwrap();
    }
    session
}

#[test]
fn the_handshake_and_the_tools_list() {
    let mut f = Fixture::new();
    let init = f.request(
        "initialize",
        json!({
            "protocolVersion": "2025-06-18",
            "capabilities": {},
            "clientInfo": { "name": "test", "version": "1" },
        }),
    );
    assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
    assert_eq!(init["result"]["serverInfo"]["name"], "weep");
    assert!(init["result"]["capabilities"]["tools"].is_object());
    let (status, body) = f.post(json!({ "jsonrpc": "2.0", "method": "notifications/initialized" }));
    assert_eq!((status, body), (202, Value::Null));
    let list = f.request("tools/list", json!({}));
    let names: Vec<&str> = list["result"]["tools"]
        .as_array()
        .unwrap()
        .iter()
        .map(|t| t["name"].as_str().unwrap())
        .collect();
    for name in [
        "list_connections",
        "test_connection",
        "create_connection",
        "edit_connection",
        "list_schemas",
        "list_objects",
        "describe_object",
        "preview_table",
        "run_sql",
        "fetch_rows",
        "cancel",
        "export_result",
        "query_history",
        "import_file",
    ] {
        assert!(names.contains(&name), "{name}");
    }
    let ping = f.request("ping", json!({}));
    assert_eq!(ping["result"], json!({}));
    let unknown = f.request("resources/list", json!({}));
    assert_eq!(unknown["error"]["code"], -32601);
    // An unknown protocol version is answered with the newest.
    let init = f.request("initialize", json!({ "protocolVersion": "1999-01-01" }));
    assert_eq!(
        init["result"]["protocolVersion"],
        weep_mcp::rpc::VERSIONS[0]
    );
}

/// Windows: the server listens on 127.0.0.1 alone (as the system lists its
/// listening sockets), and a scripted client in Node.js, configured by the
/// `.mcp.json` WEEP writes and the variables its terminals get, shakes
/// hands and lists the connections. Skipped without `node` on PATH.
#[cfg(windows)]
#[test]
fn the_server_listens_on_the_loopback_alone_and_a_scripted_client_connects() {
    let f = Fixture::new();
    let port = f.server.port();
    let script = format!(
        "Get-NetTCPConnection -State Listen -LocalPort {port} | ForEach-Object {{ $_.LocalAddress }}"
    );
    let out = std::process::Command::new("powershell")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .unwrap();
    let addresses: Vec<String> = String::from_utf8_lossy(&out.stdout)
        .split_whitespace()
        .map(str::to_string)
        .collect();
    assert_eq!(addresses, ["127.0.0.1"], "{port}");

    let node = std::env::var_os("PATH").and_then(|path| {
        std::env::split_paths(&path)
            .map(|dir| dir.join("node.exe"))
            .find(|file| file.is_file())
    });
    let Some(node) = node else {
        eprintln!("skipped, the scripted client: no node.exe on PATH");
        return;
    };
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join(weep_mcp::config::FILE);
    std::fs::write(&config, weep_mcp::config::with_entry(None).unwrap()).unwrap();
    let client = dir.path().join("client.mjs");
    std::fs::write(
        &client,
        r#"import { readFileSync } from "node:fs";
const config = JSON.parse(readFileSync(process.argv[2], "utf8"));
const entry = config.mcpServers["weep-database"];
const fill = (text) => text.replace(/\$\{(\w+)\}/g, (_, name) => process.env[name] ?? "");
const url = fill(entry.url);
const headers = { "Content-Type": "application/json", "Accept": "application/json, text/event-stream" };
for (const [name, value] of Object.entries(entry.headers)) headers[name] = fill(value);
let id = 0;
async function call(method, params) {
  const body = { jsonrpc: "2.0", method, params };
  if (!method.startsWith("notifications/")) body.id = ++id;
  const answer = await fetch(url, { method: "POST", headers, body: JSON.stringify(body) });
  if (answer.status === 202) return null;
  if (answer.status !== 200) throw new Error(method + ": " + answer.status + " " + await answer.text());
  return (await answer.json()).result;
}
const init = await call("initialize", { protocolVersion: "2025-06-18", capabilities: {}, clientInfo: { name: "node", version: "1" } });
headers["MCP-Protocol-Version"] = init.protocolVersion;
await call("notifications/initialized", {});
const tools = await call("tools/list", {});
const listed = await call("tools/call", { name: "list_connections", arguments: {} });
console.log(JSON.stringify({ server: init.serverInfo.name, tools: tools.tools.length, listed: JSON.parse(listed.content[0].text) }));
"#,
    )
    .unwrap();
    let key = f.path.strip_prefix("/mcp/").unwrap();
    let out = std::process::Command::new(node)
        .arg(&client)
        .arg(&config)
        .envs(f.server.env(key))
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let said: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(said["server"], "weep");
    assert!(said["tools"].as_u64().unwrap() >= 14, "{said}");
    let names = said["listed"]["connections"].to_string();
    assert!(names.contains("Shop"), "{said}");
}

#[test]
fn the_door_is_shut_without_the_token() {
    let f = Fixture::new();
    let port = f.server.port();
    let body = json!({ "jsonrpc": "2.0", "id": 1, "method": "ping" }).to_string();
    let (status, head, _) = send(port, "POST", &f.path, &[], &body);
    assert_eq!(status, 401);
    assert!(head
        .to_ascii_lowercase()
        .contains("www-authenticate: bearer"));
    let (status, _, _) = send(
        port,
        "POST",
        &f.path,
        &[("Authorization", "Bearer nope")],
        &body,
    );
    assert_eq!(status, 401);
    let auth = format!("Bearer {}", f.server.token());
    // A web page's origin, and another workspace's path.
    let (status, _, _) = send(
        port,
        "POST",
        &f.path,
        &[("Authorization", &auth), ("Origin", "https://evil.example")],
        &body,
    );
    assert_eq!(status, 403);
    let (status, _, _) = send(
        port,
        "POST",
        "/mcp/elsewhere",
        &[("Authorization", &auth)],
        &body,
    );
    assert_eq!(status, 404);
    // The only workspace answers at `/mcp` too.
    let (status, _, _) = send(port, "POST", "/mcp", &[("Authorization", &auth)], &body);
    assert_eq!(status, 200);
    let (status, head, _) = send(port, "GET", &f.path, &[("Authorization", &auth)], "");
    assert_eq!(status, 405);
    assert!(head.contains("Allow: POST"));
    // Gone with the workspace.
    let key = f.path.trim_start_matches("/mcp/").to_string();
    f.server.unregister(&key);
    let (status, _, _) = send(port, "POST", &f.path, &[("Authorization", &auth)], &body);
    assert_eq!(status, 404);
}

#[test]
fn schema_rows_and_an_export_on_sqlite() {
    let mut f = Fixture::new();
    f.server.set_permissions(Permissions::all_allowed());
    let (list, error) = f.call("list_connections", json!({}));
    assert!(!error);
    assert_eq!(list["connections"][0]["id"], "shop");
    assert_eq!(list["connections"][0]["target"], "shop.db");
    let (tested, error) = f.call("test_connection", json!({ "connection": "shop" }));
    assert!(!error, "{tested}");
    assert!(tested["server"].as_str().unwrap().starts_with("SQLite"));
    let (schemas, error) = f.call("list_schemas", json!({ "connection": "shop" }));
    assert!(!error, "{schemas}");
    assert!(schemas["schemas"]
        .as_array()
        .unwrap()
        .iter()
        .any(|s| s["key"] == "main"));
    let (objects, _) = f.call(
        "list_objects",
        json!({ "connection": "shop", "schema": "main" }),
    );
    let names: Vec<&str> = objects["objects"]
        .as_array()
        .unwrap()
        .iter()
        .map(|o| o["name"].as_str().unwrap())
        .collect();
    assert!(
        names.contains(&"customers") && names.contains(&"named"),
        "{objects}"
    );
    let (views, _) = f.call(
        "list_objects",
        json!({ "connection": "shop", "schema": "main", "kind": "view" }),
    );
    assert_eq!(views["objects"].as_array().unwrap().len(), 1);
    let (described, error) = f.call(
        "describe_object",
        json!({ "connection": "shop", "schema": "main", "name": "customers" }),
    );
    assert!(!error, "{described}");
    assert_eq!(described["columns"][1]["name"], "name");
    assert_eq!(described["columns"][1]["notNull"], true);
    assert_eq!(described["keys"][0]["primary"], true);
    assert_eq!(described["indexes"][0]["name"], "customers_name");
    assert!(described["ddl"]
        .as_str()
        .unwrap()
        .starts_with("CREATE TABLE"));

    let (preview, error) = f.call(
        "preview_table",
        json!({ "connection": "shop", "schema": "main", "table": "customers", "pageSize": 5 }),
    );
    assert!(!error, "{preview}");
    assert_eq!(preview["rows"], 5);
    assert_eq!(preview["more"], true);
    let csv = preview["csv"].as_str().unwrap();
    assert!(csv.starts_with("id,name,note\n1,c1,\"\"\n2,c2,\n"), "{csv}");

    // A page past the first, then the rest of a result.
    let id = preview["resultId"].as_str().unwrap().to_string();
    let (page, _) = f.call(
        "fetch_rows",
        json!({ "resultId": id, "offset": 5, "pageSize": 3 }),
    );
    assert!(page["csv"]
        .as_str()
        .unwrap()
        .contains("\n6,c6,\n7,c7,\n8,c8,\n"));
    let (page, _) = f.call("fetch_rows", json!({ "resultId": id, "offset": 248 }));
    assert_eq!(
        (page["rows"].clone(), page["more"].clone()),
        (json!(2), json!(false))
    );

    let (exported, error) = f.call(
        "export_result",
        json!({ "resultId": id, "path": "out/customers" }),
    );
    assert!(!error, "{exported}");
    assert_eq!(exported["rows"], 250);
    let path = PathBuf::from(exported["path"].as_str().unwrap());
    assert!(path.ends_with("out/customers.csv"));
    let text = std::fs::read_to_string(&path).unwrap();
    assert_eq!(text.lines().count(), 251);
    assert!(text.starts_with("id,name,note\r\n1,c1,\"\"\r\n"));
    let (again, error) = f.call(
        "export_result",
        json!({ "resultId": id, "path": "out/customers.csv" }),
    );
    assert!(error, "{again}");
    let (outside, error) = f.call(
        "export_result",
        json!({ "resultId": id, "path": "../x.csv" }),
    );
    assert!(error, "{outside}");

    // Several statements: each answered, the first error stops the rest.
    let (ran, error) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "UPDATE customers SET note = 'x' WHERE id = 2; SELECT note FROM customers WHERE id = 2; SELECT nope; SELECT 1" }),
    );
    assert!(!error, "{ran}");
    assert_eq!(ran["results"][0]["rowsChanged"], 1);
    assert_eq!(ran["results"][1]["csv"], "note\nx\n");
    assert_eq!(ran["error"]["statement"], 3);
    assert_eq!(ran["results"].as_array().unwrap().len(), 2);
    let (failed, error) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT * FROM nothing_here" }),
    );
    assert!(error);
    assert!(failed.as_str().unwrap().contains("nothing_here"));
    let (unknown, error) = f.call(
        "run_sql",
        json!({ "connection": "elsewhere", "sql": "SELECT 1" }),
    );
    assert!(error && unknown.as_str().unwrap().contains("list_connections"));
    assert!(
        f.host.asked.lock().unwrap().is_empty(),
        "nothing asked when allowed"
    );
}

#[test]
fn asked_denied_and_the_whole_text_shown() {
    let mut f = Fixture::new();
    // The default: every category asked.
    let (_, error) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT count(*) FROM customers;\nDELETE FROM customers WHERE id = 1" }),
    );
    assert!(!error);
    {
        let asked = f.host.asked.lock().unwrap();
        assert_eq!(asked.len(), 1, "one prompt for the whole text");
        let ask = &asked[0];
        assert_eq!(ask.tool, "run_sql");
        assert_eq!(ask.connection, "Shop");
        assert_eq!(
            ask.categories,
            [weep_mcp::Category::ReadData, weep_mcp::Category::WriteData]
        );
        assert_eq!(
            ask.sql.as_deref(),
            Some("SELECT count(*) FROM customers;\nDELETE FROM customers WHERE id = 1")
        );
    }
    // The user's no.
    *f.host.answer.lock().unwrap() = Answer::Deny;
    let (words, error) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "DROP TABLE customers" }),
    );
    assert!(error);
    assert!(
        words.as_str().unwrap().contains("the user said no"),
        "{words}"
    );
    *f.host.answer.lock().unwrap() = Answer::NoAnswer;
    let (words, error) = f.call("list_schemas", json!({ "connection": "shop" }));
    assert!(
        error && words.as_str().unwrap().contains("no answer"),
        "{words}"
    );
    // A setting's deny answers at once, unasked; one denied statement
    // denies the text.
    *f.host.answer.lock().unwrap() = Answer::Allow;
    f.server.set_permissions(Permissions {
        read_data: Mode::Allow,
        write_schema: Mode::Deny,
        ..Permissions::default()
    });
    let before = f.host.asked.lock().unwrap().len();
    let (words, error) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT 1; CREATE TABLE t (a)" }),
    );
    assert!(error);
    assert!(words
        .as_str()
        .unwrap()
        .contains("weep.database.mcp.permissions.writeSchema"));
    let (_, error) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT 1" }),
    );
    assert!(!error);
    assert_eq!(
        f.host.asked.lock().unwrap().len(),
        before,
        "allowed and denied ask nothing"
    );
    // The table is still there: the denied DROP never ran.
    let (count, _) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT count(*) AS n FROM customers" }),
    );
    assert_eq!(count["csv"], "n\n249\n");
}

#[test]
fn connections_are_written_without_a_password() {
    let mut f = Fixture::new();
    let (made, error) = f.call(
        "create_connection",
        json!({ "name": "Lake", "driver": "sqlite", "file": "lake.db" }),
    );
    assert!(!error, "{made}");
    let id = made["id"].as_str().unwrap().to_string();
    let (refused, error) = f.call(
        "create_connection",
        json!({ "driver": "postgresql", "url": "postgresql://bob:secret@db/shop" }),
    );
    assert!(
        error && refused.as_str().unwrap().contains("password"),
        "{refused}"
    );
    let (refused, error) = f.call(
        "create_connection",
        json!({ "driver": "postgresql", "host": "db", "password": "secret" }),
    );
    assert!(error, "{refused}");
    let (edited, error) = f.call(
        "edit_connection",
        json!({ "connection": id, "name": "Lake 2", "readOnly": true }),
    );
    assert!(!error, "{edited}");
    let (made, error) = f.call(
        "create_connection",
        json!({ "name": "Warehouse", "driver": "postgresql", "host": "db", "port": 5433, "database": "wh", "user": "ada" }),
    );
    assert!(!error, "{made}");
    let shared = std::fs::read_to_string(f.host.root.join(".weep/connections.json")).unwrap();
    let local = std::fs::read_to_string(f.host.root.join(".weep/connections.local.json")).unwrap();
    assert!(
        shared.contains("Lake 2") && shared.contains("\"readOnly\": true"),
        "{shared}"
    );
    assert!(!shared.contains("secret") && !local.contains("secret"));
    assert!(
        local.contains("ada"),
        "the user name is the user's own: {local}"
    );
    let (list, _) = f.call("list_connections", json!({}));
    let rows = list["connections"].as_array().unwrap();
    assert_eq!(rows.len(), 3);
    assert_eq!(rows[2]["target"], "db:5433/wh");
    assert_eq!(f.host.written.lock().unwrap().len(), 3);
}

/// Step 16's fields through the tools: written as the form writes them,
/// never a secret, and never loosened by an agent.
#[test]
fn encryption_and_a_tunnel_without_a_secret_and_never_loosened() {
    let mut f = Fixture::new();
    let (made, error) = f.call(
        "create_connection",
        json!({
            "name": "Vault", "driver": "postgresql", "host": "db.internal", "database": "vault",
            "ssl": { "mode": "verify-full", "ca": "certs/ca.pem" },
            "ssh": { "host": "bastion", "user": "ada", "auth": "key", "key": "keys/id_ed25519" },
        }),
    );
    assert!(!error, "{made}");
    let id = made["id"].as_str().unwrap().to_string();
    let shared = std::fs::read_to_string(f.host.root.join(".weep/connections.json")).unwrap();
    let file: Value = serde_json::from_str(&shared).unwrap();
    let row = &file["connections"][1];
    assert_eq!(
        row["ssl"],
        json!({ "mode": "verify-full", "ca": "certs/ca.pem" })
    );
    assert_eq!(
        row["ssh"],
        json!({ "host": "bastion", "user": "ada", "auth": "key", "key": "keys/id_ed25519" })
    );
    // MySQL's own words are taken, and written in libpq's.
    let (made, error) = f.call(
        "create_connection",
        json!({ "name": "Shop", "driver": "mysql.8", "host": "db", "ssl": { "mode": "REQUIRED" } }),
    );
    assert!(!error, "{made}");
    // No secret goes in, under any name, nor anything the tunnel does not know.
    for (field, value) in [
        ("ssh", json!({ "host": "bastion", "passphrase": "s3cret" })),
        ("ssh", json!({ "host": "bastion", "password": "s3cret" })),
        ("ssl", json!({ "mode": "require", "keyPassword": "s3cret" })),
    ] {
        let (refused, error) = f.call("edit_connection", json!({ "connection": id, field: value }));
        assert!(
            error && refused.as_str().unwrap().contains("never goes through"),
            "{refused}"
        );
    }
    for (field, value, words) in [
        (
            "ssh",
            json!({ "host": "bastion", "options": "-oProxyCommand=sh" }),
            "no field",
        ),
        (
            "ssh",
            json!({ "host": "-oProxyCommand=sh" }),
            "cannot start with",
        ),
        ("ssl", json!({ "mode": "sometimes" }), "is no `ssl.mode`"),
        ("ssl", json!({ "cert": "client.pem" }), "go together"),
    ] {
        let (refused, error) = f.call("edit_connection", json!({ "connection": id, field: value }));
        assert!(
            error && refused.as_str().unwrap().contains(words),
            "{refused}"
        );
    }
    let (refused, error) = f.call(
        "create_connection",
        json!({ "driver": "sqlite", "file": "a.db", "ssl": { "mode": "require" } }),
    );
    assert!(
        error && refused.as_str().unwrap().contains("server"),
        "{refused}"
    );
    // An agent cannot loosen what protects an existing connection: a lower
    // mode (in the field or the URL), another CA where it is checked, the
    // tunnel taken away; each refused with nothing written.
    let file = f.host.root.join(".weep/connections.json");
    let unchanged = std::fs::read_to_string(&file).unwrap();
    for args in [
        json!({ "connection": id, "ssl": { "mode": "require" } }),
        json!({ "connection": id, "ssl": null }),
        json!({ "connection": id, "ssl": { "ca": "evil/ca.pem" } }),
        json!({ "connection": id, "ssl": { "ca": null } }),
        json!({ "connection": id, "ssh": null }),
    ] {
        let (refused, error) = f.call("edit_connection", args.clone());
        assert!(
            error && refused.as_str().unwrap().contains("an agent cannot"),
            "{args}: {refused}"
        );
    }
    assert_eq!(
        std::fs::read_to_string(&file).unwrap(),
        unchanged,
        "nothing written"
    );
    // What does not loosen goes through: another bastion user, the tunnel's
    // port, a client certificate.
    let (edited, error) = f.call(
        "edit_connection",
        json!({
            "connection": id,
            "ssh": { "user": "bob", "localPort": 15432 },
            "ssl": { "cert": "certs/client.pem", "key": "certs/client.key" },
        }),
    );
    assert!(!error, "{edited}");
    let file: Value = serde_json::from_str(
        &std::fs::read_to_string(f.host.root.join(".weep/connections.json")).unwrap(),
    )
    .unwrap();
    let row = &file["connections"][1];
    assert_eq!(row["ssh"]["user"], "bob");
    assert_eq!(row["ssh"]["localPort"], 15432);
    assert_eq!(row["ssh"]["host"], "bastion");
    assert_eq!(row["ssl"]["mode"], "verify-full");
    assert_eq!(row["ssl"]["cert"], "certs/client.pem");
    // Stronger is fine: Shop from REQUIRED to verify-ca with a CA.
    let shop = made["id"].as_str().unwrap();
    let (edited, error) = f.call(
        "edit_connection",
        json!({ "connection": shop, "ssl": { "mode": "VERIFY_CA", "ca": "ca.pem" } }),
    );
    assert!(!error, "{edited}");
    // A URL that names a weaker `sslmode` is the same loosening.
    let (refused, error) = f.call(
        "edit_connection",
        json!({ "connection": shop, "ssl": null, "url": "mysql://db/shop?ssl-mode=DISABLED" }),
    );
    assert!(
        error && refused.as_str().unwrap().contains("weaker"),
        "{refused}"
    );
    // The tools' schemas name both fields.
    let list = f.request("tools/list", json!({}));
    for tool in list["result"]["tools"].as_array().unwrap() {
        if tool["name"] == "create_connection" || tool["name"] == "edit_connection" {
            assert_eq!(tool["inputSchema"]["properties"]["ssl"]["type"], "object");
            assert_eq!(tool["inputSchema"]["properties"]["ssh"]["type"], "object");
        }
    }
}

/// The encryption and tunnel tests' scratch servers (weep-db's).
#[path = "../../weep-db/tests/scratch/mod.rs"]
mod scratch;

/// Step 17's tools (`import_file`, `query_history`) on step 16's
/// connections: a PostgreSQL that takes only encrypted connections, reached
/// directly with `verify-full` and through an SSH tunnel, both written in
/// the workspace's file as an agent's `create_connection` writes them.
#[test]
fn import_and_history_on_an_encrypted_and_a_tunnelled_connection() {
    use scratch::*;
    let needed = [
        "initdb",
        "postgres",
        "openssl",
        "ssh",
        "sshd",
        "ssh-keygen",
        "ssh-agent",
        "ssh-add",
    ];
    if let Some(absent) = missing(&needed) {
        eprintln!("skipped, the tools on TLS and SSH: no {absent} on PATH");
        return;
    }
    let holder = tempfile::tempdir().unwrap();
    let dir = holder.path();
    for folder in ["pki", "pg", "ssh"] {
        std::fs::create_dir(dir.join(folder)).unwrap();
    }
    let certs = certs(&dir.join("pki"), "certuser");
    let pg = postgres(&dir.join("pg"), Some(&certs));
    let sshd = sshd(&dir.join("ssh"));
    // The host is known (the question is the app's and was tested there).
    let host_key = std::fs::read_to_string(sshd.host_key.with_extension("pub")).unwrap();
    std::fs::write(
        sshd.dir.join("known_hosts"),
        format!("[127.0.0.1]:{} {host_key}", sshd.port),
    )
    .unwrap();
    let mut f = Fixture::new();
    *f.host.password.lock().unwrap() = Some(PASSWORD.to_string());
    let ca = certs.ca.display().to_string();
    let user = std::env::var("USER")
        .or_else(|_| std::env::var("USERNAME"))
        .unwrap();
    for (name, ssh) in [
        ("Direct", Value::Null),
        (
            "Tunnelled",
            json!({ "host": "agent-host", "port": sshd.port, "user": user }),
        ),
    ] {
        let mut args = json!({
            "name": name, "driver": "postgresql",
            "url": format!("postgresql://weep@localhost:{}/postgres", pg.port),
            "ssl": { "mode": "verify-full", "ca": ca },
        });
        if !ssh.is_null() {
            args["ssh"] = ssh;
        }
        let (made, error) = f.call("create_connection", args);
        assert!(!error, "{made}");
    }
    let root = f.host.root.clone();
    std::fs::write(root.join("people.csv"), "name,born\nAnn,1815\nBob,1906\n").unwrap();
    let (list, _) = f.call("list_connections", json!({}));
    let ids: Vec<String> = list["connections"].as_array().unwrap()[1..]
        .iter()
        .map(|c| c["id"].as_str().unwrap().to_string())
        .collect();
    assert_eq!(ids.len(), 2);
    for (k, id) in ids.iter().enumerate() {
        let (tested, error) = f.call("test_connection", json!({ "connection": id }));
        assert!(!error, "{tested}");
        assert!(
            tested["server"].as_str().unwrap().starts_with("PostgreSQL"),
            "{tested}"
        );
        // Encrypted end to end (pg_hba.conf takes `weep` encrypted only).
        let (ssl, error) = f.call(
            "run_sql",
            json!({ "connection": id, "sql": "SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid()" }),
        );
        assert!(!error, "{ssl}");
        assert_eq!(ssl["csv"], "ssl\ntrue\n");
        // A file imported into a new table, then into it again.
        let table = format!("people_{k}");
        let (made, error) = f.call(
            "import_file",
            json!({ "connection": id, "schema": "public", "file": "people.csv", "table": table, "create": true }),
        );
        assert!(!error, "{made}");
        assert_eq!(
            (made["rows"].clone(), made["created"].clone()),
            (json!(2), json!(true))
        );
        let (again, error) = f.call(
            "import_file",
            json!({ "connection": id, "schema": "public", "file": "people.csv", "table": table }),
        );
        assert!(!error, "{again}");
        let (count, _) = f.call(
            "run_sql",
            json!({ "connection": id, "sql": format!("SELECT count(*) AS n, min(born) AS b FROM {table}") }),
        );
        assert_eq!(count["csv"], "n,b\n4,1815\n");
        // The history the console kept for the connection.
        let record = weep_db::history::Record::new(
            &format!("SELECT * FROM {table}"),
            &Ok(Outcome::Changed(0)),
            Duration::from_millis(4),
            std::time::SystemTime::now(),
            Some("q.sql".into()),
            id,
        );
        weep_db::history::record(
            &f.host.config,
            &root,
            id,
            &weep_db::Driver::Postgresql,
            &record,
            weep_db::history::Limits::default(),
            std::time::SystemTime::now(),
        )
        .unwrap();
        let (runs, error) = f.call("query_history", json!({ "connection": id }));
        assert!(!error, "{runs}");
        assert_eq!(runs["runs"][0]["sql"], format!("SELECT * FROM {table}"));
    }
    // The tunnel's connection went through the tunnel: the server saw it
    // come from its own loopback, and the worker said so.
    let (tunnelled, _) = f.call("list_connections", json!({}));
    assert_eq!(tunnelled["connections"][2]["state"], "connected");
}

#[test]
fn the_query_history_as_the_console_kept_it() {
    let mut f = Fixture::new();
    let (config, root) = (f.host.config.clone(), f.host.root.clone());
    let at = std::time::SystemTime::now() - Duration::from_secs(60);
    let runs: [(&str, Result<Outcome, weep_db::Error>); 4] = [
        ("SELECT * FROM customers", Ok(Outcome::Changed(0))),
        (
            "UPDATE customers SET note = 'x' WHERE id = 2",
            Ok(Outcome::Changed(1)),
        ),
        ("SELECT * FROM customers", Ok(Outcome::Done)),
        (
            "SELECT * FROM nowhere",
            Err(weep_db::Error {
                code: Some("SQLITE_ERROR".into()),
                ..weep_db::Error::new("no such table")
            }),
        ),
    ];
    for (k, (sql, result)) in runs.iter().enumerate() {
        let record = weep_db::history::Record::new(
            sql,
            result,
            Duration::from_millis(3),
            at + Duration::from_secs(k as u64),
            Some("q.sql".into()),
            "Shop",
        );
        weep_db::history::record(
            &config,
            &root,
            "shop",
            &weep_db::Driver::Sqlite,
            &record,
            weep_db::history::Limits::default(),
            std::time::SystemTime::now(),
        )
        .unwrap();
    }
    // A statement with a password is never kept, so never given.
    let secret = weep_db::history::Record::new(
        "SELECT * FROM users WHERE password = 'hunter2'",
        &Ok(Outcome::Done),
        Duration::ZERO,
        at,
        None,
        "Shop",
    );
    assert!(!weep_db::history::record(
        &config,
        &root,
        "shop",
        &weep_db::Driver::Sqlite,
        &secret,
        weep_db::history::Limits::default(),
        std::time::SystemTime::now(),
    )
    .unwrap());
    let (all, error) = f.call("query_history", json!({ "connection": "shop" }));
    assert!(!error, "{all}");
    let sqls: Vec<&str> = all["runs"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| r["sql"].as_str().unwrap())
        .collect();
    assert_eq!(
        sqls,
        [
            "SELECT * FROM nowhere",
            "SELECT * FROM customers",
            "UPDATE customers SET note = 'x' WHERE id = 2",
            "SELECT * FROM customers"
        ]
    );
    assert_eq!(all["runs"][0]["errorCode"], "SQLITE_ERROR");
    assert_eq!(all["runs"][2]["rowsChanged"], 1);
    assert_eq!(all["runs"][2]["file"], "q.sql");
    assert!(!all.to_string().contains("hunter2"));
    // Searched, each text once, cut to a limit.
    let (found, _) = f.call(
        "query_history",
        json!({ "connection": "shop", "search": "customers select", "distinct": true }),
    );
    assert_eq!(found["runs"].as_array().unwrap().len(), 1);
    let (one, _) = f.call("query_history", json!({ "connection": "shop", "limit": 1 }));
    assert_eq!(one["runs"].as_array().unwrap().len(), 1);
    // Asked as reading data; a setting's deny answers unasked.
    assert_eq!(
        f.host.asked.lock().unwrap()[0].categories,
        [weep_mcp::Category::ReadData]
    );
    f.server.set_permissions(Permissions {
        read_data: Mode::Deny,
        ..Permissions::default()
    });
    let (words, error) = f.call("query_history", json!({ "connection": "shop" }));
    assert!(error);
    assert!(
        words.as_str().unwrap().contains("permissions.readData"),
        "{words}"
    );
}

#[test]
fn a_file_imported_into_a_table_new_or_there() {
    let mut f = Fixture::new();
    let root = f.host.root.clone();
    std::fs::write(
        root.join("people.csv"),
        "Name,Id,extra\nAnn,1001,x\nBob,1002,y\n",
    )
    .unwrap();
    // Into the table that is there: by name, any case; `extra` left out.
    let (done, error) = f.call(
        "import_file",
        json!({ "connection": "shop", "schema": "main", "file": "people.csv", "table": "customers" }),
    );
    assert!(!error, "{done}");
    assert_eq!(done["rows"], 2);
    assert_eq!(done["created"], false);
    assert_eq!(done["skippedColumns"], json!(["extra"]));
    {
        let asked = f.host.asked.lock().unwrap();
        let ask = asked.last().unwrap();
        assert_eq!(ask.tool, "import_file");
        assert_eq!(
            ask.categories,
            [
                weep_mcp::Category::ReadSchema,
                weep_mcp::Category::WriteData
            ]
        );
        assert_eq!(ask.what, "Import people.csv");
        assert_eq!(
            ask.sql.as_deref(),
            Some("INSERT INTO \"main\".\"customers\" VALUES ...; -- every row of people.csv, its columns matched by name")
        );
    }
    let (count, _) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT name FROM customers WHERE id > 1000 ORDER BY id" }),
    );
    assert_eq!(count["csv"], "name\nAnn\nBob\n");
    // A new table, its types from the file; it asks for the schema change.
    let (made, error) = f.call(
        "import_file",
        json!({ "connection": "shop", "schema": "main", "file": "people.csv", "table": "people", "create": true }),
    );
    assert!(!error, "{made}");
    assert_eq!(
        (made["rows"].clone(), made["created"].clone()),
        (json!(2), json!(true))
    );
    {
        let asked = f.host.asked.lock().unwrap();
        let ask = asked.last().unwrap();
        assert!(ask.categories.contains(&weep_mcp::Category::WriteSchema));
        let sql = ask.sql.as_deref().unwrap();
        assert!(sql.starts_with("CREATE TABLE \"main\".\"people\""), "{sql}");
        assert!(
            sql.contains("INSERT INTO \"main\".\"people\" (\"Name\", \"Id\", \"extra\")"),
            "{sql}"
        );
    }
    let (typed, _) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT typeof(Id) AS t, sum(Id) AS s FROM people" }),
    );
    assert_eq!(typed["csv"], "t,s\ninteger,2003\n");
    // Refused, nothing written: the same keys again (all or nothing), a
    // table that is there with `create`, one that is not without it, a
    // file outside the workspace.
    let (words, error) = f.call(
        "import_file",
        json!({ "connection": "shop", "schema": "main", "file": "people.csv", "table": "customers" }),
    );
    assert!(error);
    assert!(
        words.as_str().unwrap().contains("Nothing was imported"),
        "{words}"
    );
    for (args, said) in [
        (
            json!({ "table": "people", "create": true, "file": "people.csv" }),
            "is a table already",
        ),
        (
            json!({ "table": "nobody", "file": "people.csv" }),
            "there is no table",
        ),
        (
            json!({ "table": "people", "file": "../people.csv" }),
            "inside the workspace",
        ),
        (json!({ "table": "people", "file": "gone.csv" }), "gone.csv"),
    ] {
        let mut args = args.as_object().unwrap().clone();
        args.insert("connection".into(), json!("shop"));
        args.insert("schema".into(), json!("main"));
        let (words, error) = f.call("import_file", Value::Object(args));
        assert!(error && words.as_str().unwrap().contains(said), "{words}");
    }
    let (count, _) = f.call(
        "run_sql",
        json!({ "connection": "shop", "sql": "SELECT count(*) AS n FROM people" }),
    );
    assert_eq!(count["csv"], "n\n2\n");
    // A setting that denies the schema change stops a create unasked.
    f.server.set_permissions(Permissions {
        read_schema: Mode::Allow,
        write_data: Mode::Allow,
        write_schema: Mode::Deny,
        ..Permissions::default()
    });
    let (words, error) = f.call(
        "import_file",
        json!({ "connection": "shop", "schema": "main", "file": "people.csv", "table": "more", "create": true }),
    );
    assert!(
        error && words.as_str().unwrap().contains("writeSchema"),
        "{words}"
    );
}
