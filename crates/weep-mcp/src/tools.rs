//! The tools an agent is given: their names, descriptions and argument
//! schemas (WEEP's own words), and what each does through a [`Host`].
//!
//! Gated by [`crate::permission`]: each tool needs a category (a SQL text,
//! the worst of its statements' and each of them allowed), and an asked
//! category waits for the user's answer in WEEP's window. A tool that needs
//! the database may open the connection: the agent asked for it and the
//! user allowed it, which is the "asked" of WEEP's quiet rule.
//!
//! The recent queries (`query_history`, the history step's) and a file's
//! import (`import_file`, the files step's) came on 2026-12-22, each a
//! [`TOOLS`] row and an arm of [`call`].
//!
//! A connection's encryption (`ssl`) and SSH tunnel (`ssh`, step 16) are
//! fields of `create_connection` and `edit_connection` ([`apply_secure`]),
//! with two rules: no secret passes through a tool (a passphrase or password
//! is the keyring's and the app's prompt's), and an edit never loosens an
//! existing connection's encryption nor takes its tunnel away
//! ([`loosens`]). A host key is never trusted here: an unknown SSH host is
//! the user's question, on screen, at the connect.

use crate::host::{target_words, Answer, Ask, ConnectionSummary, Host};
use crate::permission::{classify_text, Category, Decision, Permissions};
use serde_json::{json, Map, Value};
use std::collections::BTreeMap;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::Duration;
use weep_db::catalog::{Schema, Table, TableKind};
use weep_db::{
    Connection, Connections, Driver, Files, Local, Options, Outcome, ServerTarget, SshAuth,
    SslMode, Target,
};

/// The rows a page gives when the agent names no size, and the most it may.
pub const PAGE: usize = 100;
pub const PAGE_MAX: usize = 1000;
/// The results kept for `fetch_rows` and `export_result` in a workspace;
/// the oldest goes first.
pub const KEPT_RESULTS: usize = 32;
/// The rows an export reads at a time.
const EXPORT_PAGE: usize = 1000;
/// The kept results' keys lie above the console's (which count up from 0).
const KEY_BASE: u64 = 1 << 62;

/// A tool's row: its name, description and the JSON schema of its
/// arguments.
pub struct ToolRow {
    pub name: &'static str,
    pub description: &'static str,
    /// `(name, type, description, required)`.
    pub arguments: &'static [(&'static str, &'static str, &'static str, bool)],
}

const CONNECTION: (&str, &str, &str, bool) = (
    "connection",
    "string",
    "The connection's id, as list_connections gives it",
    true,
);
const SSL: (&str, &str, &str, bool) = (
    "ssl",
    "object",
    "A server's encryption: {\"mode\": disable, allow, prefer, require, verify-ca or verify-full (MySQL's DISABLED, PREFERRED, REQUIRED, VERIFY_CA, VERIFY_IDENTITY too), \"ca\": the authority's certificate file (unset: the system's roots), \"cert\" and \"key\": a client certificate and its key file}. Files relative to the workspace or absolute; never a passphrase. Absent, prefer",
    false,
);
const SSH: (&str, &str, &str, bool) = (
    "ssh",
    "object",
    "A server reached through an SSH tunnel run by the system's ssh: {\"host\": a host or an alias of the user's ~/.ssh/config, \"port\", \"user\", \"auth\": agent (the default: the user's agent and configuration), key or password, \"key\": the private key file for key, \"localPort\": the tunnel's local port (unset: any free one)}. Never a passphrase or password: WEEP asks the user when the tunnel needs one, and asks the user whether to trust a host it does not know",
    false,
);
const SCHEMA: (&str, &str, &str, bool) = (
    "schema",
    "string",
    "The schema's key, as list_schemas gives it",
    true,
);

/// Every tool, in the order `tools/list` gives them.
pub const TOOLS: &[ToolRow] = &[
    ToolRow {
        name: "list_connections",
        description: "List the database connections of the WEEP workspace this server belongs to: id, name, driver, where it goes, whether it is read-only and open. Call it first; every other tool takes a connection id from it. Never lists a password.",
        arguments: &[],
    },
    ToolRow {
        name: "test_connection",
        description: "Open a connection on the side and say which database and version answered, and how long a small query took. Needs the read-schema permission. Where a password is needed, WEEP asks the user for it in its own window; never pass one.",
        arguments: &[CONNECTION],
    },
    ToolRow {
        name: "create_connection",
        description: "Add a connection to the workspace's .weep/connections.json. Give `file` for SQLite or DuckDB (relative to the workspace, or :memory:), or `host`, `port` and `database` (or one `url`) for PostgreSQL, MySQL or MariaDB, with `ssl` and `ssh` where the server needs them. Never a password or an SSH passphrase: WEEP asks the user for one when the connection opens. Returns the new id.",
        arguments: &[
            ("name", "string", "A name for the connection", false),
            ("driver", "string", "sqlite, postgresql, mysql.8, mariadb or duckdb", true),
            ("file", "string", "A file database's path", false),
            ("host", "string", "A server's host", false),
            ("port", "integer", "A server's port", false),
            ("database", "string", "The database on the server", false),
            ("url", "string", "The whole address instead (postgresql://user@host:port/db, sqlite:path); no password in it", false),
            ("user", "string", "The user name, kept in the per-user file", false),
            ("readOnly", "boolean", "Nothing is written through it", false),
            SSL,
            SSH,
        ],
    },
    ToolRow {
        name: "edit_connection",
        description: "Change a connection of the workspace's .weep/connections.json: only the fields given change (within `ssl` and `ssh` too; null removes one). The same fields as create_connection; never a password or an SSH passphrase. An edit cannot make the encryption weaker (a lower `ssl.mode`, or another `ssl.ca` where the certificate is checked) nor take the SSH tunnel away: the user does that in WEEP's form.",
        arguments: &[
            CONNECTION,
            ("name", "string", "A new name", false),
            ("file", "string", "A file database's path", false),
            ("host", "string", "A server's host", false),
            ("port", "integer", "A server's port", false),
            ("database", "string", "The database on the server", false),
            ("url", "string", "The whole address; an empty text removes it", false),
            ("user", "string", "The user name", false),
            ("readOnly", "boolean", "Nothing is written through it", false),
            SSL,
            SSH,
        ],
    },
    ToolRow {
        name: "list_schemas",
        description: "List a connection's schemas: key (what the other tools take), name, database, whether it is current, the system's, and whether its objects were read. Needs the read-schema permission.",
        arguments: &[CONNECTION],
    },
    ToolRow {
        name: "list_objects",
        description: "List a schema's tables, views, routines and sequences, reading them from the database first where they are not known yet. Needs the read-schema permission.",
        arguments: &[
            CONNECTION,
            SCHEMA,
            ("kind", "string", "Only this kind: table, view, routine or sequence", false),
        ],
    },
    ToolRow {
        name: "describe_object",
        description: "Describe a table, view or routine: columns with types, nullability and defaults, keys, foreign keys, indexes, checks, triggers, and its DDL where the database keeps it. Needs the read-schema permission.",
        arguments: &[
            CONNECTION,
            SCHEMA,
            ("name", "string", "The object's name", true),
        ],
    },
    ToolRow {
        name: "preview_table",
        description: "The first rows of a table or view, as CSV, with a result id for fetch_rows and export_result. Needs the read-data permission.",
        arguments: &[
            CONNECTION,
            SCHEMA,
            ("table", "string", "The table's or view's name", true),
            ("pageSize", "integer", "Rows to give (default 100, at most 1000)", false),
        ],
    },
    ToolRow {
        name: "run_sql",
        description: "Run SQL on a connection: one statement or several separated by semicolons, in order, stopping at the first error. Each statement that gives rows answers with its first page as CSV (NULL an empty field, an empty text \"\") and a result id. Each statement needs its permission: reading data, changing data, or changing the schema; the user may be asked, and sees the exact text, so send it readable. Runs on the connection's session in its transaction mode.",
        arguments: &[
            CONNECTION,
            ("sql", "string", "The SQL text", true),
            ("pageSize", "integer", "Rows of each result's first page (default 100, at most 1000)", false),
        ],
    },
    ToolRow {
        name: "fetch_rows",
        description: "More rows of a result run_sql or preview_table gave, as CSV: from `offset` (0 is the first row). The next offset is this one plus the rows given, while `more` is true.",
        arguments: &[
            ("resultId", "string", "The result's id", true),
            ("offset", "integer", "The first row to give, from 0", true),
            ("pageSize", "integer", "Rows to give (default 100, at most 1000)", false),
        ],
    },
    ToolRow {
        name: "cancel",
        description: "Stop the statement a connection is running (one the agent or the user started).",
        arguments: &[CONNECTION],
    },
    ToolRow {
        name: "export_result",
        description: "Write every row of a result to a new file inside the workspace (never over an existing one). Formats: csv. Returns the file's path and the rows written.",
        arguments: &[
            ("resultId", "string", "The result's id", true),
            ("path", "string", "The new file, relative to the workspace", true),
            ("format", "string", "csv (the default)", false),
        ],
    },
    ToolRow {
        name: "query_history",
        description: "The statements recently run on a connection from WEEP's SQL files, newest first: the text, when it ran, how long it took, and what it gave (rows, rows changed, done, failed with the database's error code, cancelled). A statement that could hold a password, a key or a token is never kept. Needs the read-data permission (a statement's text may hold values).",
        arguments: &[
            CONNECTION,
            ("search", "string", "Words each statement must hold, in any order, case aside", false),
            ("limit", "integer", "At most this many runs (default 50, at most 1000)", false),
            ("distinct", "boolean", "Each statement text once, with its newest run", false),
        ],
    },
    ToolRow {
        name: "import_file",
        description: "Import a CSV, TSV, Parquet or spreadsheet file of the workspace into a table: the file's columns mapped to the table's by name, every row in one transaction, so a failure imports nothing and names the row. The table must exist, unless `create` is true: then it is made from the file's columns with types inferred for the database. Needs the read-schema and change-data permissions, and change-schema with `create`.",
        arguments: &[
            CONNECTION,
            SCHEMA,
            ("file", "string", "The file, relative to the workspace", true),
            ("table", "string", "The table's name", true),
            ("create", "boolean", "Make the table (it must not exist); default false", false),
            ("delimiter", "string", "A CSV file's delimiter, one character (found out otherwise)", false),
            ("header", "boolean", "Whether the first row names the columns (guessed otherwise)", false),
            ("sheet", "string", "A spreadsheet's sheet (the first otherwise)", false),
        ],
    },
];

/// The tools as `tools/list` gives them.
pub fn list() -> Value {
    let tools: Vec<Value> = TOOLS
        .iter()
        .map(|tool| {
            let mut properties = Map::new();
            let mut required = Vec::new();
            for (name, kind, description, needed) in tool.arguments {
                properties.insert(
                    name.to_string(),
                    json!({ "type": kind, "description": description }),
                );
                if *needed {
                    required.push(json!(name));
                }
            }
            json!({
                "name": tool.name,
                "description": tool.description,
                "inputSchema": {
                    "type": "object",
                    "properties": properties,
                    "required": required,
                    "additionalProperties": false,
                },
            })
        })
        .collect();
    json!({ "tools": tools })
}

/// A result kept for later pages and an export.
#[derive(Clone, Debug)]
struct KeptResult {
    connection: String,
    key: u64,
    columns: Vec<weep_db::Column>,
    /// The first page, which the session does not keep where it was all.
    first: Vec<Vec<weep_db::Value>>,
    /// The session keeps the rest under `key`.
    more: bool,
}

/// What a workspace's route remembers between calls.
#[derive(Default)]
pub struct Results {
    next: u64,
    /// By id, oldest first.
    kept: Vec<(String, KeptResult)>,
}

/// What a call needs besides its arguments.
pub struct Context<'a> {
    pub host: &'a dyn Host,
    pub permissions: Permissions,
    pub ask_timeout: Duration,
    pub results: &'a Mutex<Results>,
}

/// A call's answer: its JSON, or an error's words for the agent.
pub type Answered = Result<Value, String>;

fn text_arg<'a>(args: &'a Map<String, Value>, name: &str) -> Result<&'a str, String> {
    match args.get(name) {
        Some(Value::String(text)) => Ok(text),
        Some(_) => Err(format!("`{name}` must be a string")),
        None => Err(format!("`{name}` is missing")),
    }
}

fn optional_text(args: &Map<String, Value>, name: &str) -> Result<Option<String>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(text)) => Ok(Some(text.clone())),
        Some(_) => Err(format!("`{name}` must be a string")),
    }
}

fn number_arg(args: &Map<String, Value>, name: &str) -> Result<Option<u64>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => value
            .as_u64()
            .map(Some)
            .ok_or_else(|| format!("`{name}` must be a whole number, 0 or more")),
    }
}

fn page_size(args: &Map<String, Value>) -> Result<usize, String> {
    Ok(number_arg(args, "pageSize")?
        .map_or(PAGE, |n| n as usize)
        .clamp(1, PAGE_MAX))
}

/// Calls a tool by name.
pub fn call(cx: &Context, name: &str, args: &Map<String, Value>) -> Answered {
    match name {
        "list_connections" => Ok(list_connections(cx.host)),
        "test_connection" => test_connection(cx, args),
        "create_connection" => create_connection(cx, args),
        "edit_connection" => edit_connection(cx, args),
        "list_schemas" => list_schemas(cx, args),
        "list_objects" => list_objects(cx, args),
        "describe_object" => describe_object(cx, args),
        "preview_table" => preview_table(cx, args),
        "run_sql" => run_sql(cx, args),
        "fetch_rows" => fetch_rows(cx, args),
        "cancel" => cancel(cx, args),
        "export_result" => export_result(cx, args),
        "query_history" => query_history(cx, args),
        "import_file" => import_file(cx, args),
        _ => Err(format!("WEEP has no tool `{name}`")),
    }
}

fn summary_json(summary: &ConnectionSummary) -> Value {
    json!({
        "id": summary.id,
        "name": summary.name,
        "driver": summary.driver.id(),
        "scope": summary.scope,
        "target": summary.target,
        "readOnly": summary.read_only,
        "state": summary.state,
        "server": summary.server,
    })
}

fn list_connections(host: &dyn Host) -> Value {
    let connections: Vec<Value> = host.connections().iter().map(summary_json).collect();
    json!({ "connections": connections })
}

fn connection(cx: &Context, args: &Map<String, Value>) -> Result<ConnectionSummary, String> {
    let id = text_arg(args, "connection")?;
    cx.host
        .connections()
        .into_iter()
        .find(|c| c.id == id)
        .ok_or_else(|| format!("there is no connection `{id}`: list_connections gives the ids"))
}

/// Lets the call run, or says why not: a category denied by the settings,
/// or the user's no.
fn gate(
    cx: &Context,
    tool: &str,
    connection: &ConnectionSummary,
    needed: &[Category],
    what: &str,
    sql: Option<String>,
) -> Result<(), String> {
    match cx.permissions.decide(needed) {
        Decision::Allow => Ok(()),
        Decision::Deny(category) => Err(format!(
            "denied: WEEP's setting `{}` does not let an agent {} (the user can change it in WEEP's settings)",
            category.key(),
            category.words()
        )),
        Decision::Ask(categories) => {
            let ask = Ask {
                tool: tool.to_string(),
                connection: connection.name.clone(),
                categories,
                what: what.to_string(),
                sql,
            };
            match cx.host.ask(&ask, cx.ask_timeout) {
                Answer::Allow => Ok(()),
                Answer::Deny => Err("denied: the user said no to this call in WEEP".to_string()),
                Answer::NoAnswer => Err(format!(
                    "denied: the user gave no answer in WEEP within {} seconds",
                    cx.ask_timeout.as_secs()
                )),
            }
        }
    }
}

fn test_connection(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    gate(
        cx,
        "test_connection",
        &connection,
        &[Category::ReadSchema],
        "Test the connection",
        None,
    )?;
    let tested = cx.host.test(&connection.id)?;
    Ok(json!({
        "connection": connection.id,
        "server": tested.server,
        "tookMs": tested.took.as_millis() as u64,
    }))
}

/// The fields a create or an edit sets on a connection.
fn apply_fields(
    row: &mut Connection,
    local: &mut Local,
    args: &Map<String, Value>,
) -> Result<(), String> {
    if let Some(name) = optional_text(args, "name")? {
        row.name = name;
    }
    if let Some(file) = optional_text(args, "file")? {
        row.file = Some(file).filter(|f| !f.is_empty());
    }
    if let Some(host) = optional_text(args, "host")? {
        row.host = Some(host).filter(|h| !h.is_empty());
    }
    if let Some(port) = number_arg(args, "port")? {
        row.port = Some(u16::try_from(port).map_err(|_| "`port` is too big".to_string())?);
    }
    if let Some(database) = optional_text(args, "database")? {
        row.database = Some(database).filter(|d| !d.is_empty());
    }
    if let Some(url) = optional_text(args, "url")? {
        row.url = Some(url).filter(|u| !u.trim().is_empty());
        row.driver_from_url();
    }
    if let Some(user) = optional_text(args, "user")? {
        local.user = Some(user).filter(|u| !u.is_empty());
    }
    match args.get("readOnly") {
        None | Some(Value::Null) => {}
        Some(Value::Bool(on)) => row.options.read_only = *on,
        Some(_) => return Err("`readOnly` must be true or false".into()),
    }
    apply_secure(row, args)?;
    if args.keys().any(|k| k.eq_ignore_ascii_case("password")) || !row.leaks().is_empty() {
        return Err(
            "a password never goes through WEEP's server: leave it out, and WEEP asks the user for it when the connection opens"
                .into(),
        );
    }
    Ok(())
}

/// The words of a refused secret.
const NO_SECRET: &str = "a passphrase or password never goes through WEEP's server: leave it out, and WEEP asks the user for it when the tunnel needs it";

/// Whether a key names a secret: what no tool takes.
fn is_secret_key(key: &str) -> bool {
    let key = key.to_ascii_lowercase();
    ["password", "passphrase", "secret", "pass", "pwd", "token"]
        .iter()
        .any(|word| key.contains(word))
}

/// An object argument's fields, each key one of `allowed`; a secret's key
/// refused with [`NO_SECRET`]. `None`: the argument is `null` (removed).
fn object_arg<'a>(
    value: &'a Value,
    name: &str,
    allowed: &[&str],
) -> Result<Option<&'a Map<String, Value>>, String> {
    let fields = match value {
        Value::Null => return Ok(None),
        Value::Object(fields) => fields,
        _ => return Err(format!("`{name}` must be an object or null")),
    };
    for key in fields.keys() {
        if is_secret_key(key) {
            return Err(NO_SECRET.into());
        }
        if !allowed.contains(&key.as_str()) {
            return Err(format!(
                "`{name}` has no field `{key}`: {}",
                allowed.join(", ")
            ));
        }
    }
    Ok(Some(fields))
}

/// A file field: a path, an empty text or null for none.
fn file_field(
    fields: &Map<String, Value>,
    name: &str,
    slot: &mut Option<String>,
) -> Result<(), String> {
    match fields.get(name) {
        None => {}
        Some(Value::Null) => *slot = None,
        Some(Value::String(text)) => *slot = Some(text.clone()).filter(|t| !t.trim().is_empty()),
        Some(_) => return Err(format!("`{name}` must be a string")),
    }
    Ok(())
}

fn port_field(
    fields: &Map<String, Value>,
    name: &str,
    slot: &mut Option<u16>,
) -> Result<(), String> {
    match fields.get(name) {
        None => {}
        Some(Value::Null) => *slot = None,
        Some(value) => {
            let port = value
                .as_u64()
                .and_then(|p| u16::try_from(p).ok())
                .filter(|p| *p > 0)
                .ok_or_else(|| format!("`{name}` must be a port, 1 to 65535"))?;
            *slot = Some(port);
        }
    }
    Ok(())
}

/// `ssl` and `ssh` of a create or an edit, each field given changing (a
/// `null` object removes it). A file database has neither.
fn apply_secure(row: &mut Connection, args: &Map<String, Value>) -> Result<(), String> {
    let given = |name: &str| args.get(name).is_some();
    if (given("ssl") || given("ssh")) && row.driver.is_file() {
        return Err("only a server's connection is encrypted or goes through SSH".into());
    }
    if let Some(value) = args.get("ssl") {
        match object_arg(value, "ssl", &["mode", "ca", "cert", "key"])? {
            None => row.ssl = None,
            Some(fields) => {
                let mut ssl = row.ssl.clone().unwrap_or_default();
                if row.ssl.is_none() {
                    ssl.mode = SslMode::Prefer;
                }
                match fields.get("mode") {
                    None | Some(Value::Null) => {}
                    Some(Value::String(word)) => {
                        ssl.mode = SslMode::try_from(word.clone())?;
                    }
                    Some(_) => return Err("`mode` must be a string".into()),
                }
                file_field(fields, "ca", &mut ssl.ca)?;
                file_field(fields, "cert", &mut ssl.cert)?;
                file_field(fields, "key", &mut ssl.key)?;
                if ssl.mode == SslMode::Disable
                    && (ssl.ca.is_some() || ssl.cert.is_some() || ssl.key.is_some())
                {
                    return Err("`ssl.mode` disable takes no certificate files".into());
                }
                if ssl.cert.is_some() != ssl.key.is_some() {
                    return Err("`ssl.cert` and `ssl.key` go together".into());
                }
                row.ssl = Some(ssl);
            }
        }
    }
    if let Some(value) = args.get("ssh") {
        let allowed = ["host", "port", "user", "auth", "key", "localPort"];
        match object_arg(value, "ssh", &allowed)? {
            None => row.ssh = None,
            Some(fields) => {
                let mut ssh = row.ssh.clone().unwrap_or_default();
                match fields.get("host") {
                    None => {}
                    Some(Value::String(host)) => ssh.host = host.trim().to_string(),
                    Some(_) => return Err("`host` must be a string".into()),
                }
                if ssh.host.is_empty() {
                    return Err("`ssh.host` is missing: a host or an alias of ~/.ssh/config".into());
                }
                if ssh.host.starts_with('-') {
                    return Err("`ssh.host` cannot start with `-`".into());
                }
                port_field(fields, "port", &mut ssh.port)?;
                port_field(fields, "localPort", &mut ssh.local_port)?;
                file_field(fields, "user", &mut ssh.user)?;
                file_field(fields, "key", &mut ssh.key)?;
                match fields.get("auth") {
                    None | Some(Value::Null) => {}
                    Some(Value::String(word)) => {
                        ssh.auth = match word.to_ascii_lowercase().as_str() {
                            "agent" => SshAuth::Agent,
                            "key" => SshAuth::Key,
                            "password" => SshAuth::Password,
                            _ => {
                                return Err(format!(
                                    "`ssh.auth` `{word}` is none of agent, key or password"
                                ))
                            }
                        }
                    }
                    Some(_) => return Err("`auth` must be a string".into()),
                }
                if ssh.auth == SshAuth::Key && ssh.key.is_none() {
                    return Err("`ssh.auth` key needs `ssh.key`, the private key file".into());
                }
                row.ssh = Some(ssh);
            }
        }
    }
    Ok(())
}

/// Why an edit from `before` to `after` is refused, where it would loosen
/// what protects the connection: a weaker encryption mode, another CA
/// where the certificate is checked, the SSH tunnel taken away. The modes
/// are those a connect works by (`ServerTarget::effective_ssl_mode`), so a
/// URL's `sslmode` counts as the field does.
fn loosens(before: &ServerTarget, after: &ServerTarget) -> Option<String> {
    let (was, now) = (before.effective_ssl_mode(), after.effective_ssl_mode());
    if now.weaker_than(was) {
        return Some(format!(
            "an agent cannot make a connection's encryption weaker (`{}` to `{}`): the user does that in WEEP's form",
            was.id(),
            now.id()
        ));
    }
    let ca = |server: &ServerTarget| server.ssl.as_ref().and_then(|ssl| ssl.ca.clone());
    if was.verifies() && ca(before) != ca(after) {
        return Some(
            "an agent cannot change the authority a connection's certificate is checked against (`ssl.ca`): the user does that in WEEP's form"
                .into(),
        );
    }
    if before.ssh.is_some() && after.ssh.is_none() {
        return Some(
            "an agent cannot take a connection's SSH tunnel away: the user does that in WEEP's form"
                .into(),
        );
    }
    None
}

fn workspace_files(cx: &Context) -> (Files, PathBuf) {
    let root = cx.host.root();
    (Files::workspace(&root), root)
}

fn create_connection(cx: &Context, args: &Map<String, Value>) -> Answered {
    let driver: Driver = text_arg(args, "driver")?.to_ascii_lowercase().into();
    if !driver.is_supported() {
        return Err(format!(
            "WEEP has no driver `{}`: sqlite, postgresql, mysql.8, mariadb or duckdb",
            driver.id()
        ));
    }
    let mut row = Connection {
        driver,
        options: Options::default(),
        ..Connection::default()
    };
    let mut local = Local::default();
    apply_fields(&mut row, &mut local, args)?;
    let (files, root) = workspace_files(cx);
    row.target(&root, Some(&local))?;
    let mut connections = Connections::load(&files)?;
    let key = connections.add(row, local, &root);
    connections.save(&files)?;
    let name = connections
        .get(&key)
        .map(|c| c.name.clone())
        .unwrap_or_default();
    cx.host
        .connections_written(&format!("An agent added the connection {name}"));
    Ok(json!({ "id": key, "name": name }))
}

fn edit_connection(cx: &Context, args: &Map<String, Value>) -> Answered {
    let id = text_arg(args, "connection")?;
    if id.starts_with(crate::host::USER_PREFIX) {
        return Err("only the workspace's connections can be edited through WEEP's server".into());
    }
    let (files, root) = workspace_files(cx);
    let mut connections = Connections::load(&files)?;
    let Some(row) = connections.get(id).cloned() else {
        return Err(format!(
            "there is no connection `{id}` in the workspace: list_connections gives the ids"
        ));
    };
    let index = connections
        .shared
        .connections
        .iter()
        .position(|c| c.key() == id)
        .unwrap_or_default();
    let mut edited = row.clone();
    let mut local = connections.local(id).cloned().unwrap_or_default();
    let before = row.target(&root, connections.local(id)).ok();
    apply_fields(&mut edited, &mut local, args)?;
    let after = edited.target(&root, Some(&local))?;
    if let (Some(Target::Server(before)), Target::Server(after)) = (&before, &after) {
        if let Some(why) = loosens(before, after) {
            return Err(why);
        }
    }
    let new_name = std::mem::replace(&mut edited.name, row.name.clone());
    if let Some(slot) = connections.get_mut(id) {
        *slot = edited;
    }
    connections.set_local(id, local);
    connections.rename(id, &new_name);
    connections.save(&files)?;
    // A connection without an id is known by its name, which may be new.
    let key = connections
        .shared
        .connections
        .get(index)
        .map_or_else(|| id.to_string(), |c| c.key().to_string());
    let name = connections
        .get(&key)
        .map(|c| c.name.clone())
        .unwrap_or_default();
    cx.host
        .connections_written(&format!("An agent changed the connection {name}"));
    Ok(json!({ "id": key, "name": name, "target": connections.get(&key).map(target_words) }))
}

fn list_schemas(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    gate(
        cx,
        "list_schemas",
        &connection,
        &[Category::ReadSchema],
        "List the schemas",
        None,
    )?;
    let catalog = cx.host.catalog(&connection.id, None)?;
    let schemas: Vec<Value> = catalog
        .schemas
        .iter()
        .map(|s| {
            json!({
                "key": s.key(),
                "name": s.name,
                "database": s.database,
                "current": s.current,
                "system": s.system,
                "loaded": s.loaded,
            })
        })
        .collect();
    Ok(json!({ "connection": connection.id, "schemas": schemas }))
}

/// The schema `key` with its objects read.
fn loaded_schema(
    cx: &Context,
    connection: &ConnectionSummary,
    key: &str,
) -> Result<Schema, String> {
    let catalog = cx.host.catalog(&connection.id, Some(key))?;
    let schema = catalog
        .schema(key)
        .or_else(|| catalog.schemas.iter().find(|s| s.name == key))
        .ok_or_else(|| format!("there is no schema `{key}`: list_schemas gives the keys"))?;
    // Named by its name alone (`public` for PostgreSQL's `postgres:public`):
    // the read above was for no schema, so read it by its key.
    if !schema.loaded && schema.key() != key {
        let real = schema.key();
        let catalog = cx.host.catalog(&connection.id, Some(&real))?;
        if let Some(schema) = catalog.schema(&real) {
            return Ok(schema.clone());
        }
    }
    Ok(schema.clone())
}

fn kind_name(kind: TableKind) -> &'static str {
    match kind {
        TableKind::Table => "table",
        TableKind::View => "view",
        TableKind::MaterializedView => "materialized view",
        TableKind::Virtual => "virtual table",
        TableKind::Foreign => "foreign table",
    }
}

fn list_objects(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    let key = text_arg(args, "schema")?;
    let only = optional_text(args, "kind")?.map(|k| k.to_ascii_lowercase());
    gate(
        cx,
        "list_objects",
        &connection,
        &[Category::ReadSchema],
        &format!("List the objects of {key}"),
        None,
    )?;
    let schema = loaded_schema(cx, &connection, key)?;
    let wanted = |kind: &str| match only.as_deref() {
        None => true,
        Some("view") => kind.ends_with("view"),
        Some("table") => kind.ends_with("table"),
        Some(other) => other == kind,
    };
    let mut objects = Vec::new();
    for table in schema.tables.iter().filter(|t| !t.system) {
        let kind = kind_name(table.kind);
        if wanted(kind) {
            objects.push(json!({ "name": table.name, "kind": kind, "comment": table.comment }));
        }
    }
    if wanted("routine") {
        for routine in &schema.routines {
            objects.push(json!({
                "name": routine.name,
                "kind": "routine",
                "arguments": routine.arguments,
                "returns": routine.returns,
            }));
        }
    }
    if wanted("sequence") {
        for sequence in &schema.sequences {
            objects.push(json!({ "name": sequence, "kind": "sequence" }));
        }
    }
    Ok(json!({ "schema": schema.key(), "objects": objects }))
}

fn table_json(schema: &Schema, table: &Table) -> Value {
    let columns: Vec<Value> = table
        .columns
        .iter()
        .map(|c| {
            json!({
                "name": c.name,
                "type": c.type_name,
                "notNull": c.not_null,
                "default": c.default,
                "generated": c.generated,
                "comment": c.comment,
            })
        })
        .collect();
    let keys: Vec<Value> = table
        .keys
        .iter()
        .map(|k| json!({ "name": k.name, "primary": k.primary, "columns": k.columns }))
        .collect();
    let foreign: Vec<Value> = table
        .foreign_keys
        .iter()
        .map(|f| {
            json!({
                "name": f.name,
                "columns": f.columns,
                "schema": f.schema,
                "table": f.table,
                "to": f.to,
                "onUpdate": f.on_update,
                "onDelete": f.on_delete,
            })
        })
        .collect();
    let indexes: Vec<Value> = table
        .indexes
        .iter()
        .map(|i| json!({ "name": i.name, "unique": i.unique, "columns": i.columns, "ddl": i.source }))
        .collect();
    let checks: Vec<Value> = table
        .checks
        .iter()
        .map(|c| json!({ "name": c.name, "expression": c.expression }))
        .collect();
    let triggers: Vec<Value> = table
        .triggers
        .iter()
        .map(|t| json!({ "name": t.name, "ddl": t.source }))
        .collect();
    json!({
        "schema": schema.key(),
        "name": table.name,
        "kind": kind_name(table.kind),
        "comment": table.comment,
        "columns": columns,
        "keys": keys,
        "foreignKeys": foreign,
        "indexes": indexes,
        "checks": checks,
        "triggers": triggers,
        "rowId": table.row_id,
        "ddl": table.source,
    })
}

fn describe_object(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    let key = text_arg(args, "schema")?;
    let name = text_arg(args, "name")?;
    gate(
        cx,
        "describe_object",
        &connection,
        &[Category::ReadSchema],
        &format!("Describe {name} in {key}"),
        None,
    )?;
    let schema = loaded_schema(cx, &connection, key)?;
    let found = schema.table(name).or_else(|| {
        schema
            .tables
            .iter()
            .find(|t| t.name.eq_ignore_ascii_case(name))
    });
    if let Some(table) = found {
        return Ok(table_json(&schema, table));
    }
    let routines: Vec<Value> = schema
        .routines
        .iter()
        .filter(|r| r.name.eq_ignore_ascii_case(name))
        .map(|r| {
            json!({
                "schema": schema.key(),
                "name": r.name,
                "kind": format!("{:?}", r.kind).to_ascii_lowercase(),
                "arguments": r.arguments,
                "returns": r.returns,
                "comment": r.comment,
                "ddl": r.source,
            })
        })
        .collect();
    match routines.len() {
        0 if schema
            .sequences
            .iter()
            .any(|s| s.eq_ignore_ascii_case(name)) =>
        {
            Ok(json!({ "schema": schema.key(), "name": name, "kind": "sequence" }))
        }
        0 => Err(format!(
            "there is no `{name}` in `{key}`: list_objects gives the names"
        )),
        1 => Ok(routines.into_iter().next().unwrap_or_default()),
        _ => Ok(json!({ "routines": routines })),
    }
}

/// The statement a preview runs: every column of the table, qualified by
/// its schema (and DuckDB's database), each name in the dialect's quotes
/// (MySQL's backticks).
pub fn preview_sql(driver: &Driver, schema: &Schema, table: &str) -> String {
    let mut parts = Vec::new();
    if let (Driver::Duckdb, Some(database)) = (driver, &schema.database) {
        parts.push(driver.quote(database));
    }
    parts.push(driver.quote(&schema.name));
    parts.push(driver.quote(table));
    format!("SELECT * FROM {}", parts.join("."))
}

fn preview_table(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    let key = text_arg(args, "schema")?;
    let table = text_arg(args, "table")?;
    let size = page_size(args)?;
    // The schema from its key alone: nothing is read before the gate.
    let (database, name) = match key.split_once(':') {
        Some((d, n)) => (Some(d.to_string()), n.to_string()),
        None => (None, key.to_string()),
    };
    let schema = Schema {
        database,
        name,
        ..Schema::default()
    };
    let sql = preview_sql(&connection.driver, &schema, table);
    gate(
        cx,
        "preview_table",
        &connection,
        &[Category::ReadData],
        &format!("Preview {table}"),
        Some(sql.clone()),
    )?;
    run_one(cx, &connection.id, &sql, size)
}

/// The kind of a statement's outcome, for the agent.
fn run_one(cx: &Context, connection: &str, sql: &str, size: usize) -> Answered {
    let key = {
        let mut results = cx.results.lock().map_err(|_| "the server is broken")?;
        results.next += 1;
        KEY_BASE + results.next
    };
    let outcome = cx
        .host
        .run(connection, key, sql, size)
        .map_err(|e| e.to_string())?;
    Ok(match outcome {
        Outcome::Rows(page) => {
            let id = format!("r{}", key - KEY_BASE);
            let answer = rows_json(&id, &page.columns, &page.rows, 0, page.more);
            keep(
                cx,
                id,
                KeptResult {
                    connection: connection.to_string(),
                    key,
                    columns: page.columns,
                    first: page.rows,
                    more: page.more,
                },
            );
            answer
        }
        Outcome::Changed(count) => json!({ "rowsChanged": count }),
        Outcome::Plan(plan) => json!({ "plan": plan.raw }),
        Outcome::Done => json!({ "done": true }),
    })
}

fn keep(cx: &Context, id: String, kept: KeptResult) {
    let Ok(mut results) = cx.results.lock() else {
        return;
    };
    results.kept.push((id, kept));
    while results.kept.len() > KEPT_RESULTS {
        let (_, old) = results.kept.remove(0);
        if old.more {
            cx.host.discard(&old.connection, old.key);
        }
    }
}

/// A value as a CSV field: NULL empty, an empty text `""`.
fn csv_value(value: &weep_db::Value) -> String {
    match value {
        weep_db::Value::Null => String::new(),
        weep_db::Value::Text(text) if text.is_empty() => "\"\"".to_string(),
        other => weep_db::grid::csv_field(&other.to_string()),
    }
}

/// Rows as CSV lines (`\n` between records), the header first when asked.
pub fn csv(columns: &[weep_db::Column], rows: &[Vec<weep_db::Value>], header: bool) -> String {
    let mut out = String::new();
    if header {
        let names: Vec<String> = columns
            .iter()
            .map(|c| weep_db::grid::csv_field(&c.name))
            .collect();
        out.push_str(&names.join(","));
        out.push('\n');
    }
    for row in rows {
        let fields: Vec<String> = row.iter().map(csv_value).collect();
        out.push_str(&fields.join(","));
        out.push('\n');
    }
    out
}

fn rows_json(
    id: &str,
    columns: &[weep_db::Column],
    rows: &[Vec<weep_db::Value>],
    offset: usize,
    more: bool,
) -> Value {
    let described: Vec<Value> = columns
        .iter()
        .map(|c| json!({ "name": c.name, "type": c.type_name }))
        .collect();
    json!({
        "resultId": id,
        "columns": described,
        "offset": offset,
        "rows": rows.len(),
        "more": more,
        "csv": csv(columns, rows, true),
    })
}

fn run_sql(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    let text = text_arg(args, "sql")?;
    let size = page_size(args)?;
    let statements = classify_text(text, &connection.driver);
    if statements.is_empty() {
        return Err("the text holds no statement".into());
    }
    let mut needed: Vec<Category> = statements.iter().map(|(_, c)| *c).collect();
    needed.sort();
    needed.dedup();
    let what = match statements.len() {
        1 => "Run SQL".to_string(),
        n => format!("Run {n} SQL statements"),
    };
    gate(
        cx,
        "run_sql",
        &connection,
        &needed,
        &what,
        Some(text.to_string()),
    )?;
    let mut results = Vec::new();
    for (index, (sql, _)) in statements.iter().enumerate() {
        match run_one(cx, &connection.id, sql, size) {
            Ok(answer) => results.push(answer),
            // Stopped at the first error: the call's error when nothing
            // ran before it, else what ran and the error.
            Err(error) if index == 0 => return Err(error),
            Err(error) => {
                return Ok(json!({
                    "results": results,
                    "error": { "statement": index + 1, "sql": sql, "message": error },
                }));
            }
        }
    }
    if results.len() == 1 {
        return Ok(results.remove(0));
    }
    Ok(json!({ "results": results }))
}

fn kept(cx: &Context, id: &str) -> Result<KeptResult, String> {
    let results = cx.results.lock().map_err(|_| "the server is broken")?;
    results
        .kept
        .iter()
        .find(|(k, _)| k == id)
        .map(|(_, r)| r.clone())
        .ok_or_else(|| format!("there is no result `{id}` (only the last {KEPT_RESULTS} are kept): run the statement again"))
}

/// Rows `from..from + size` of a kept result, with whether more follow.
fn page_of(
    cx: &Context,
    result: &KeptResult,
    from: usize,
    size: usize,
) -> Result<(Vec<Vec<weep_db::Value>>, bool), String> {
    if !result.more || from + size <= result.first.len() {
        let end = (from + size).min(result.first.len());
        let rows = result
            .first
            .get(from.min(end)..end)
            .unwrap_or_default()
            .to_vec();
        let more = end < result.first.len() || (result.more && end >= result.first.len());
        return Ok((rows, more));
    }
    let page = cx
        .host
        .fetch(&result.connection, result.key, from, size)
        .map_err(|e| e.to_string())?;
    Ok((page.rows, page.more))
}

fn fetch_rows(cx: &Context, args: &Map<String, Value>) -> Answered {
    let id = text_arg(args, "resultId")?;
    let offset = number_arg(args, "offset")?.unwrap_or(0) as usize;
    let size = page_size(args)?;
    let result = kept(cx, id)?;
    let (rows, more) = page_of(cx, &result, offset, size)?;
    Ok(rows_json(id, &result.columns, &rows, offset, more))
}

fn cancel(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    let found = cx.host.cancel(&connection.id);
    Ok(json!({ "cancelled": found }))
}

/// The formats an export writes. The files step adds its own here.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Csv,
}

impl Format {
    pub fn parse(text: Option<&str>) -> Result<Format, String> {
        match text.map(str::to_ascii_lowercase).as_deref() {
            None | Some("csv") => Ok(Format::Csv),
            Some(other) => Err(format!("WEEP cannot export as `{other}` yet: csv")),
        }
    }

    fn extension(self) -> &'static str {
        match self {
            Format::Csv => "csv",
        }
    }
}

/// Where an export goes: inside `root`, a new file, the format's extension
/// added to a name with none.
pub fn export_path(root: &Path, text: &str, format: Format) -> Result<PathBuf, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("`path` is empty".into());
    }
    let mut path = root.join(text);
    if !crate::host::inside(root, &path) {
        return Err("the file must be inside the workspace".into());
    }
    if path.extension().is_none() {
        path.set_extension(format.extension());
    }
    if std::fs::symlink_metadata(&path).is_ok() {
        return Err(format!(
            "{} exists: WEEP writes an export only to a new file",
            path.display()
        ));
    }
    Ok(path)
}

fn export_result(cx: &Context, args: &Map<String, Value>) -> Answered {
    let id = text_arg(args, "resultId")?;
    let format = Format::parse(optional_text(args, "format")?.as_deref())?;
    let result = kept(cx, id)?;
    let root = cx.host.root();
    let path = export_path(&root, text_arg(args, "path")?, format)?;
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(|e| format!("{}: {e}", parent.display()))?;
    }
    let said = |e: std::io::Error| format!("{}: {e}", path.display());
    let mut file = std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(&path)
        .map_err(said)?;
    let mut written = 0usize;
    let mut header = true;
    loop {
        let (rows, more) = match page_of(cx, &result, written, EXPORT_PAGE) {
            Ok(page) => page,
            Err(e) => {
                drop(file);
                let _ = std::fs::remove_file(&path);
                return Err(e);
            }
        };
        let text = csv(&result.columns, &rows, header).replace('\n', "\r\n");
        file.write_all(text.as_bytes()).map_err(said)?;
        header = false;
        written += rows.len();
        if !more || rows.is_empty() {
            break;
        }
    }
    file.flush().map_err(said)?;
    Ok(json!({
        "path": path.display().to_string(),
        "rows": written,
        "format": format.extension(),
    }))
}

/// The history rows an agent gets when it names no limit, and the most.
pub const HISTORY_PAGE: usize = 50;
pub const HISTORY_MAX: usize = 1000;

fn bool_arg(args: &Map<String, Value>, name: &str) -> Result<Option<bool>, String> {
    match args.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::Bool(on)) => Ok(Some(*on)),
        Some(_) => Err(format!("`{name}` must be true or false")),
    }
}

/// A run as the agent gets it.
pub fn record_json(record: &weep_db::history::Record) -> Value {
    use weep_db::history::Kept;
    let mut out = json!({
        "sql": record.sql,
        "ranAtMs": record.at,
        "tookMs": record.took,
        "outcome": weep_db::history::outcome_words(&record.outcome),
    });
    let fields = out.as_object_mut().expect("an object");
    match &record.outcome {
        Kept::Rows { fetched, more } => {
            fields.insert("rows".into(), json!(fetched));
            fields.insert("more".into(), json!(more));
        }
        Kept::Changed(count) => {
            fields.insert("rowsChanged".into(), json!(count));
        }
        Kept::Failed { code } => {
            fields.insert("failed".into(), json!(true));
            if let Some(code) = code {
                fields.insert("errorCode".into(), json!(code));
            }
        }
        Kept::Cancelled => {
            fields.insert("cancelled".into(), json!(true));
        }
        Kept::Done => {}
    }
    if let Some(file) = &record.file {
        fields.insert("file".into(), json!(file));
    }
    out
}

fn query_history(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    let limit = match number_arg(args, "limit")? {
        None => HISTORY_PAGE,
        Some(0) => return Err("`limit` must be at least 1".into()),
        Some(n) => (n as usize).min(HISTORY_MAX),
    };
    let query = weep_db::history::Query {
        text: optional_text(args, "search")?.unwrap_or_default(),
        limit,
        distinct: bool_arg(args, "distinct")?.unwrap_or(false),
    };
    gate(
        cx,
        "query_history",
        &connection,
        &[Category::ReadData],
        "Read the query history",
        None,
    )?;
    let runs = cx.host.history(&connection.id, &query)?;
    let runs: Vec<Value> = runs.iter().map(record_json).collect();
    Ok(json!({ "connection": connection.id, "runs": runs }))
}

/// The file an import reads: inside the workspace, there, a file.
pub fn import_path(root: &Path, text: &str) -> Result<PathBuf, String> {
    let text = text.trim();
    if text.is_empty() {
        return Err("`file` is empty".into());
    }
    let path = root.join(text);
    if !crate::host::inside(root, &path) {
        return Err("the file must be inside the workspace".into());
    }
    match std::fs::metadata(&path) {
        Ok(meta) if meta.is_file() => Ok(path),
        Ok(_) => Err(format!("{} is no file", path.display())),
        Err(e) => Err(format!("{}: {e}", path.display())),
    }
}

/// What an import is to do, worked out from the file and the catalog: the
/// job, and the file's columns no table column takes.
pub fn import_job(
    path: &Path,
    options: weep_db::datafile::Options,
    driver: &Driver,
    schema: &Schema,
    table: &str,
    create: bool,
) -> Result<(weep_db::import::Job, Vec<String>), String> {
    use weep_db::import;
    let source = weep_db::datafile::Source::open(path, &options).map_err(|e| e.message)?;
    let columns = source.columns();
    if columns.is_empty() {
        return Err(format!("{} has no columns", path.display()));
    }
    let existing = schema.table(table);
    let (mapping, targets, new_types) = match (existing, create) {
        (Some(_), true) => {
            return Err(format!(
                "“{table}” is a table already: leave `create` out to import into it"
            ))
        }
        (None, false) => {
            return Err(format!(
                "there is no table “{table}” in {}: pass `create` true to make it from the file",
                schema.name
            ))
        }
        (Some(t), false) => (
            import::auto_map(&columns, &t.columns),
            t.columns.clone(),
            None,
        ),
        (None, true) => {
            let kinds = import::source_kinds(&source).map_err(|e| e.message)?;
            let types: Vec<String> = kinds.iter().map(|k| k.sql(driver)).collect();
            (
                columns.iter().map(|c| Some(c.name.clone())).collect(),
                Vec::new(),
                Some(types),
            )
        }
    };
    let problems = import::check(&columns, &mapping, table, &targets, create);
    if !problems.is_empty() {
        let words: Vec<String> = problems.iter().map(|p| p.words()).collect();
        return Err(format!("the import cannot start: {}", words.join("; ")));
    }
    let pairs: Vec<(usize, String, String)> = mapping
        .iter()
        .enumerate()
        .filter_map(|(ix, target)| {
            let target = target.clone()?;
            let type_name = match &new_types {
                Some(types) => types[ix].clone(),
                None => targets
                    .iter()
                    .find(|c| c.name == target)
                    .map(|c| c.type_name.clone())
                    .unwrap_or_default(),
            };
            Some((ix, target, type_name))
        })
        .collect();
    let skipped: Vec<String> = mapping
        .iter()
        .zip(&columns)
        .filter(|(t, _)| t.is_none())
        .map(|(_, c)| c.name.clone())
        .collect();
    let create = create.then(|| {
        pairs
            .iter()
            .map(|(_, name, ty)| (name.clone(), ty.clone()))
            .collect()
    });
    Ok((
        import::Job {
            path: path.to_path_buf(),
            options,
            schema: Some(schema.name.clone()),
            table: table.to_string(),
            create,
            pairs,
        },
        skipped,
    ))
}

fn import_file(cx: &Context, args: &Map<String, Value>) -> Answered {
    let connection = connection(cx, args)?;
    let key = text_arg(args, "schema")?.to_string();
    let table = text_arg(args, "table")?.trim().to_string();
    if table.is_empty() {
        return Err("`table` is empty".into());
    }
    let file = text_arg(args, "file")?;
    let path = import_path(&cx.host.root(), file)?;
    let create = bool_arg(args, "create")?.unwrap_or(false);
    let mut options = weep_db::datafile::Options::for_path(&path);
    if let Some(delimiter) = optional_text(args, "delimiter")? {
        let mut chars = delimiter.chars();
        match (chars.next(), chars.next()) {
            (Some(c), None) => options.csv.delimiter = Some(c),
            _ => return Err("`delimiter` must be one character".into()),
        }
    }
    if let Some(header) = bool_arg(args, "header")? {
        options.csv.header = Some(header);
        options.header = Some(header);
    }
    options.sheet = optional_text(args, "sheet")?;
    let mut needed = vec![Category::ReadSchema, Category::WriteData];
    if create {
        needed.push(Category::WriteSchema);
    }
    // What the user is shown: the file and the statements, as a run's
    // card shows its SQL (the new table's from the file's own columns;
    // the existing table's columns are known only after the schema read).
    let what = format!("Import {file}");
    let sql = import_preview(
        &path,
        &options,
        &connection.driver,
        &key,
        &table,
        create,
        file,
    );
    gate(cx, "import_file", &connection, &needed, &what, Some(sql))?;
    let schema = loaded_schema(cx, &connection, &key)?;
    let (job, skipped) = import_job(&path, options, &connection.driver, &schema, &table, create)?;
    let imported = cx.host.import(&connection.id, job)?;
    Ok(json!({
        "table": table,
        "schema": schema.key(),
        "rows": imported.rows,
        "created": imported.created,
        "skippedColumns": skipped,
    }))
}

/// The statements an import's card shows: the `CREATE TABLE` a new
/// table gets, then the `INSERT` with a note of where its rows come from.
fn import_preview(
    path: &Path,
    options: &weep_db::datafile::Options,
    driver: &Driver,
    key: &str,
    table: &str,
    create: bool,
    file: &str,
) -> String {
    use weep_db::import;
    let schema = key.rsplit(':').next().unwrap_or(key);
    let name = import::table_name(Some(schema), table, driver);
    let source = weep_db::datafile::Source::open(path, options).ok();
    let columns: Vec<String> = source
        .as_ref()
        .map(|s| s.columns().into_iter().map(|c| c.name).collect())
        .unwrap_or_default();
    let mut out = String::new();
    if create {
        let kinds = source
            .as_ref()
            .and_then(|s| import::source_kinds(s).ok())
            .unwrap_or_default();
        if kinds.len() == columns.len() && !columns.is_empty() {
            let typed: Vec<(String, String)> = columns
                .iter()
                .cloned()
                .zip(kinds.iter().map(|k| k.sql(driver)))
                .collect();
            out.push_str(&import::create_sql(Some(schema), table, &typed, driver));
            out.push_str(";\n");
            let quoted: Vec<String> = columns.iter().map(|c| driver.quote(c)).collect();
            out.push_str(&format!(
                "INSERT INTO {name} ({}) VALUES ...; -- every row of {file}",
                quoted.join(", ")
            ));
            return out;
        }
    }
    out.push_str(&format!(
        "INSERT INTO {name} VALUES ...; -- every row of {file}, its columns matched by name"
    ));
    out
}

/// The tools' names, for a test that each has a row and an arm.
pub fn names() -> BTreeMap<&'static str, usize> {
    TOOLS.iter().enumerate().map(|(i, t)| (t.name, i)).collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_db::{Column, Value as V};

    #[test]
    fn every_tool_has_a_schema_and_a_description() {
        let list = list();
        let tools = list["tools"].as_array().unwrap();
        assert_eq!(tools.len(), TOOLS.len());
        assert_eq!(names().len(), TOOLS.len(), "names are unique");
        for tool in tools {
            assert!(tool["description"].as_str().unwrap().len() > 20);
            assert_eq!(tool["inputSchema"]["type"], "object");
        }
    }

    #[test]
    fn csv_tells_null_from_empty() {
        let columns = vec![
            Column {
                name: "a".into(),
                ..Column::default()
            },
            Column {
                name: "b,c".into(),
                ..Column::default()
            },
        ];
        let rows = vec![
            vec![V::Null, V::Text(String::new())],
            vec![V::Int(1), V::Text("x\"y".into())],
        ];
        assert_eq!(
            csv(&columns, &rows, true),
            "a,\"b,c\"\n,\"\"\n1,\"x\"\"y\"\n"
        );
    }

    #[test]
    fn a_preview_quotes_its_names() {
        let schema = Schema {
            database: Some("lake".into()),
            name: "main".into(),
            ..Schema::default()
        };
        assert_eq!(
            preview_sql(&Driver::Duckdb, &schema, "my \"t\""),
            "SELECT * FROM \"lake\".\"main\".\"my \"\"t\"\"\""
        );
        assert_eq!(
            preview_sql(
                &Driver::Postgresql,
                &Schema {
                    database: Some("shop".into()),
                    name: "public".into(),
                    ..Schema::default()
                },
                "t"
            ),
            "SELECT * FROM \"public\".\"t\""
        );
        let shop = Schema {
            name: "shop".into(),
            ..Schema::default()
        };
        assert_eq!(
            preview_sql(&Driver::Mariadb, &shop, "my`t"),
            "SELECT * FROM `shop`.`my``t`"
        );
    }

    #[test]
    fn an_export_stays_in_the_workspace_and_new() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        assert_eq!(
            export_path(root, "out/x", Format::Csv).unwrap(),
            root.join("out/x.csv")
        );
        assert!(export_path(root, "../x.csv", Format::Csv).is_err());
        assert!(export_path(root, "/etc/x.csv", Format::Csv).is_err());
        std::fs::write(root.join("there.csv"), "").unwrap();
        assert!(export_path(root, "there.csv", Format::Csv).is_err());
        assert!(Format::parse(Some("xlsx")).is_err());
    }
}
