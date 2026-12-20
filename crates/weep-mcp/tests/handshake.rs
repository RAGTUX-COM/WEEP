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
    workers: Mutex<HashMap<String, Worker>>,
    answer: Mutex<Answer>,
    asked: Mutex<Vec<Ask>>,
    written: Mutex<Vec<String>>,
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
    fn new(root: PathBuf) -> SessionHost {
        SessionHost {
            root,
            workers: Mutex::new(HashMap::new()),
            answer: Mutex::new(Answer::Allow),
            asked: Mutex::new(Vec::new()),
            written: Mutex::new(Vec::new()),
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
                password: None,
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
        let root = dir.path().to_path_buf();
        let db = root.join("shop.db");
        let conn = rusqlite_setup(&db);
        drop(conn);
        std::fs::create_dir_all(root.join(".weep")).unwrap();
        std::fs::write(
            root.join(".weep/connections.json"),
            r#"{"connections": [{"id": "shop", "name": "Shop", "driver": "sqlite", "file": "shop.db"}]}"#,
        )
        .unwrap();
        let host = Arc::new(SessionHost::new(root));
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
