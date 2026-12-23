//! MySQL and MariaDB through `mysql_async`, on a tokio runtime of the
//! session's own thread (as `pg`). Statements go in the text protocol, whose
//! values arrive in the server's own text form, each column with the table
//! and column it comes from (`org_table`, `org_name`), which editing a
//! result needs.
//!
//! - A page: the rows past it are not read. A statement that only reads is
//!   stopped with `KILL QUERY` from a second connection of the session's
//!   own (made at the first page that needs it), and what the server had
//!   sent already is read and dropped; any other runs to its end.
//! - A result kept for its later pages stays open on the connection, read a
//!   page at a time ([`Stream`]). The connection runs nothing else meanwhile,
//!   so the session reads an open one to its end before any other request,
//!   as it does DuckDB's; a stream dropped before its end has its rest
//!   stopped and dropped before the next statement.
//! - Cancel is `KILL QUERY` on a connection of its own, from any thread.
//! - The transaction's state is the server's: the `SERVER_STATUS_IN_TRANS`
//!   flag of its last OK packet (after an error, which has none, a `DO 0`
//!   asks again). A failed statement leaves a transaction as it was, so there
//!   is no failed state and no savepoint round each statement.
//! - Warnings are the session's notices (`SHOW WARNINGS` after a statement
//!   the server counted some for).
//!
//! A value of a zero date (`0000-00-00`) is the text the server sends, as
//! every date and time is; `BIT(1)` is a boolean and a wider `BIT` its
//! number; a spatial value is its bytes (the SRID, then the WKB).

use crate::catalog::{
    action, chosen, flag, name, text, Catalog, Check, ForeignKey, Index, Key, Routine, RoutineKind,
    Row, Schema, Table, TableKind, Trigger, EXPRESSION,
};
use crate::connections::{Auth, Isolation, Options, ServerInfo, ServerTarget, Target};
use crate::session::{Canceller, Credentials, CLOSED_RESULT};
use crate::tls::{Tls, Try};
use crate::value::{
    changes_rows, only_reads, Column, Error, ErrorKind, Notice, Origin, Outcome, ResultSet, Value,
};
use mysql_async::consts::{ColumnFlags, ColumnType, StatusFlags};
use mysql_async::prelude::Queryable;
use mysql_async::{ClientIdentity, Conn, Opts, OptsBuilder, QueryResult, SslOpts, TextProtocol};
use std::collections::HashMap;
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::Duration;
use tokio::runtime::{Builder, Runtime};

/// How long a connect may take before it is given up.
const CONNECT_TIMEOUT: Duration = Duration::from_secs(10);

/// `ER_QUERY_INTERRUPTED`: a statement stopped by `KILL QUERY`.
const INTERRUPTED: u16 = 1317;

/// The databases every server has of its own.
const SYSTEM: [&str; 4] = ["information_schema", "mysql", "performance_schema", "sys"];

/// How a column's text is read into a [`Value`].
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Read {
    Int,
    Unsigned,
    Float,
    Exact,
    /// `BIT(1)`: a boolean.
    Bit,
    /// A wider `BIT`, sent as its bytes: a number.
    Bits,
    Text,
    Bytes,
    /// Dates, times, JSON: the server's text.
    Other,
}

fn read_of(column: &mysql_async::Column) -> Read {
    let flags = column.flags();
    let binary = column.character_set() == 63;
    match column.column_type() {
        ColumnType::MYSQL_TYPE_TINY
        | ColumnType::MYSQL_TYPE_SHORT
        | ColumnType::MYSQL_TYPE_INT24
        | ColumnType::MYSQL_TYPE_LONG
        | ColumnType::MYSQL_TYPE_LONGLONG
        | ColumnType::MYSQL_TYPE_YEAR => {
            if flags.contains(ColumnFlags::UNSIGNED_FLAG) {
                Read::Unsigned
            } else {
                Read::Int
            }
        }
        ColumnType::MYSQL_TYPE_FLOAT | ColumnType::MYSQL_TYPE_DOUBLE => Read::Float,
        ColumnType::MYSQL_TYPE_DECIMAL | ColumnType::MYSQL_TYPE_NEWDECIMAL => Read::Exact,
        ColumnType::MYSQL_TYPE_BIT if column.column_length() == 1 => Read::Bit,
        ColumnType::MYSQL_TYPE_BIT => Read::Bits,
        ColumnType::MYSQL_TYPE_GEOMETRY | ColumnType::MYSQL_TYPE_VECTOR => Read::Bytes,
        ColumnType::MYSQL_TYPE_ENUM | ColumnType::MYSQL_TYPE_SET => Read::Text,
        ColumnType::MYSQL_TYPE_TINY_BLOB
        | ColumnType::MYSQL_TYPE_MEDIUM_BLOB
        | ColumnType::MYSQL_TYPE_LONG_BLOB
        | ColumnType::MYSQL_TYPE_BLOB
        | ColumnType::MYSQL_TYPE_VAR_STRING
        | ColumnType::MYSQL_TYPE_VARCHAR
        | ColumnType::MYSQL_TYPE_STRING => {
            if binary && !flags.intersects(ColumnFlags::ENUM_FLAG | ColumnFlags::SET_FLAG) {
                Read::Bytes
            } else {
                Read::Text
            }
        }
        _ => Read::Other,
    }
}

/// A column's type as the protocol tells it, in the catalog's spelling
/// (`int unsigned`, `decimal(10,2)`, `varchar`). The protocol does not tell
/// `TEXT` from `MEDIUMTEXT`, nor a `BOOLEAN` from a `TINYINT`.
fn type_name(column: &mysql_async::Column) -> String {
    let flags = column.flags();
    let unsigned = flags.contains(ColumnFlags::UNSIGNED_FLAG);
    let binary = column.character_set() == 63;
    let base = match column.column_type() {
        ColumnType::MYSQL_TYPE_TINY => "tinyint",
        ColumnType::MYSQL_TYPE_SHORT => "smallint",
        ColumnType::MYSQL_TYPE_INT24 => "mediumint",
        ColumnType::MYSQL_TYPE_LONG => "int",
        ColumnType::MYSQL_TYPE_LONGLONG => "bigint",
        ColumnType::MYSQL_TYPE_FLOAT => "float",
        ColumnType::MYSQL_TYPE_DOUBLE => "double",
        ColumnType::MYSQL_TYPE_DECIMAL | ColumnType::MYSQL_TYPE_NEWDECIMAL => {
            // The length counts the sign and the point.
            let scale = u32::from(column.decimals());
            let precision = column
                .column_length()
                .saturating_sub(u32::from(scale > 0) + u32::from(!unsigned));
            let unsigned = if unsigned { " unsigned" } else { "" };
            return format!("decimal({precision},{scale}){unsigned}");
        }
        ColumnType::MYSQL_TYPE_DATE | ColumnType::MYSQL_TYPE_NEWDATE => "date",
        ColumnType::MYSQL_TYPE_TIME | ColumnType::MYSQL_TYPE_TIME2 => "time",
        ColumnType::MYSQL_TYPE_DATETIME | ColumnType::MYSQL_TYPE_DATETIME2 => "datetime",
        ColumnType::MYSQL_TYPE_TIMESTAMP | ColumnType::MYSQL_TYPE_TIMESTAMP2 => "timestamp",
        ColumnType::MYSQL_TYPE_YEAR => "year",
        ColumnType::MYSQL_TYPE_BIT => return format!("bit({})", column.column_length()),
        ColumnType::MYSQL_TYPE_JSON => "json",
        ColumnType::MYSQL_TYPE_GEOMETRY => "geometry",
        ColumnType::MYSQL_TYPE_VECTOR => "vector",
        ColumnType::MYSQL_TYPE_NULL => "null",
        _ if flags.contains(ColumnFlags::ENUM_FLAG) => "enum",
        _ if flags.contains(ColumnFlags::SET_FLAG) => "set",
        ColumnType::MYSQL_TYPE_ENUM => "enum",
        ColumnType::MYSQL_TYPE_SET => "set",
        ColumnType::MYSQL_TYPE_TINY_BLOB
        | ColumnType::MYSQL_TYPE_MEDIUM_BLOB
        | ColumnType::MYSQL_TYPE_LONG_BLOB
        | ColumnType::MYSQL_TYPE_BLOB => {
            if binary {
                "blob"
            } else {
                "text"
            }
        }
        ColumnType::MYSQL_TYPE_VAR_STRING | ColumnType::MYSQL_TYPE_VARCHAR => {
            if binary {
                "varbinary"
            } else {
                "varchar"
            }
        }
        ColumnType::MYSQL_TYPE_STRING => {
            if binary {
                "binary"
            } else {
                "char"
            }
        }
        _ => "",
    };
    let numeric = matches!(
        column.column_type(),
        ColumnType::MYSQL_TYPE_TINY
            | ColumnType::MYSQL_TYPE_SHORT
            | ColumnType::MYSQL_TYPE_INT24
            | ColumnType::MYSQL_TYPE_LONG
            | ColumnType::MYSQL_TYPE_LONGLONG
            | ColumnType::MYSQL_TYPE_FLOAT
            | ColumnType::MYSQL_TYPE_DOUBLE
    );
    if numeric && unsigned {
        format!("{base} unsigned")
    } else {
        base.to_string()
    }
}

/// A value from the server's text form (a `BIT`'s bytes), read as `read`.
fn value(raw: Option<&mysql_async::Value>, read: Read) -> Value {
    let bytes = match raw {
        Some(mysql_async::Value::Bytes(bytes)) => bytes.as_slice(),
        Some(mysql_async::Value::NULL) | None => return Value::Null,
        // The text protocol sends nothing else.
        Some(other) => return Value::Other(other.as_sql(true)),
    };
    let text = || String::from_utf8_lossy(bytes).into_owned();
    let whole = |n: u64| match i64::try_from(n) {
        Ok(n) => Value::Int(n),
        Err(_) => Value::Number(n.to_string()),
    };
    match read {
        Read::Int => text()
            .parse()
            .map_or_else(|_| Value::Other(text()), Value::Int),
        Read::Unsigned => text().parse().map_or_else(|_| Value::Other(text()), whole),
        Read::Float => text()
            .parse()
            .map_or_else(|_| Value::Other(text()), Value::Float),
        Read::Exact => Value::Number(text()),
        Read::Bit => Value::Bool(bytes.iter().any(|byte| *byte != 0)),
        Read::Bits if bytes.len() <= 8 => {
            whole(bytes.iter().fold(0, |n, byte| n << 8 | u64::from(*byte)))
        }
        Read::Bits | Read::Bytes => Value::Bytes(bytes.to_vec()),
        Read::Text => Value::Text(text()),
        Read::Other => Value::Other(text()),
    }
}

fn origin(column: &mysql_async::Column) -> Option<Origin> {
    let schema = column.schema_str();
    let table = column.org_table_str();
    let name = column.org_name_str();
    // A derived table's or an expression's column names no base table.
    (!schema.is_empty() && !table.is_empty() && !name.is_empty()).then(|| Origin {
        schema: Some(schema.into_owned()),
        table: table.into_owned(),
        column: name.into_owned(),
    })
}

fn columns(described: &[mysql_async::Column]) -> Vec<Column> {
    described
        .iter()
        .map(|column| Column {
            name: column.name_str().into_owned(),
            type_name: type_name(column),
            origin: origin(column),
        })
        .collect()
}

fn row(row: &mysql_async::Row, reads: &[Read]) -> Vec<Value> {
    reads
        .iter()
        .enumerate()
        .map(|(index, read)| value(row.as_ref(index), *read))
        .collect()
}

/// Where a syntax error is, from the server's words (`... near 'frm t' at
/// line 2`): the text quoted is the statement's from that place on.
fn position(sql: &str, message: &str) -> Option<usize> {
    let start = message.find(" near '")? + " near '".len();
    let (near, line) = message[start..].rsplit_once("' at line ")?;
    let line: usize = line.trim().parse().ok()?;
    let line_start = match line {
        0 | 1 => 0,
        line => sql.match_indices('\n').nth(line - 2)?.0 + 1,
    };
    let rest = sql.get(line_start..)?;
    // MariaDB cuts a long text with `...`.
    let byte = if near.is_empty() {
        sql.trim_end().len()
    } else if let Some(at) = rest.find(near) {
        line_start + at
    } else {
        line_start + rest.find(near.strip_suffix("...")?)?
    };
    Some(sql[..byte].chars().count())
}

fn is_interrupted(e: &mysql_async::Error) -> bool {
    matches!(e, mysql_async::Error::Server(server) if server.code == INTERRUPTED)
}

/// The driver's error in WEEP's terms; `sql` is the statement it came from,
/// for a syntax error's place.
fn error(e: mysql_async::Error, sql: &str) -> Error {
    match e {
        mysql_async::Error::Server(server) => Error {
            position: position(sql, &server.message),
            code: Some(server.code.to_string()),
            kind: match server.code {
                // ER_ACCESS_DENIED_ERROR, ER_ACCESS_DENIED_NO_PASSWORD_ERROR.
                1045 | 1698 => ErrorKind::Auth,
                INTERRUPTED => ErrorKind::Cancelled,
                _ => ErrorKind::Other,
            },
            message: server.message,
        },
        other => Error::new(other.to_string()),
    }
}

/// Whether the error left the connection of no more use.
fn breaks(e: &mysql_async::Error) -> bool {
    matches!(
        e,
        mysql_async::Error::Io(_)
            | mysql_async::Error::Driver(mysql_async::DriverError::ConnectionClosed)
    )
}

fn runtime() -> Result<Runtime, Error> {
    Builder::new_current_thread()
        .enable_io()
        .enable_time()
        .build()
        .map_err(|e| Error::new(e.to_string()))
}

/// The operating system's user, MySQL's client's default.
fn os_user() -> Option<String> {
    ["USER", "LOGNAME", "USERNAME"]
        .iter()
        .find_map(|name| std::env::var(name).ok())
        .filter(|user| !user.is_empty())
}

/// A text as a MySQL string literal, whatever `NO_BACKSLASH_ESCAPES` says:
/// one with a backslash goes as its UTF-8 bytes.
pub(crate) fn literal(text: &str) -> String {
    if text.contains('\\') {
        let hex: String = text.bytes().map(|b| format!("{b:02X}")).collect();
        format!("_utf8mb4 X'{hex}'")
    } else {
        format!("'{}'", text.replace('\'', "''"))
    }
}

/// Percent-encoding for a URL's query.
fn encode(text: &str) -> String {
    text.bytes()
        .map(|b| match b {
            b'A'..=b'Z' | b'a'..=b'z' | b'0'..=b'9' | b'-' | b'_' | b'.' | b'~' => {
                (b as char).to_string()
            }
            b => format!("%{b:02X}"),
        })
        .collect()
}

/// What the connection is opened with. A host that is a path, or a
/// `socket` property, is a Unix socket; the other properties go through the
/// crate's own reader of a URL's query, so each it knows works and one it
/// does not is an error naming it.
fn opts(server: &ServerTarget, user: &str, password: Option<&str>) -> Result<Opts, Error> {
    let mut params = server.params.clone();
    let socket = params
        .remove("socket")
        .or_else(|| server.host.starts_with('/').then(|| server.host.clone()));
    let prefer_socket = params.contains_key("prefer_socket");
    let base = if params.is_empty() {
        Opts::default()
    } else {
        let query: Vec<String> = params
            .iter()
            .map(|(key, value)| format!("{}={}", encode(key), encode(value)))
            .collect();
        Opts::from_url(&format!("mysql://localhost/?{}", query.join("&")))
            .map_err(|e| Error::new(e.to_string()))?
    };
    let (host, port) = server.dial();
    let mut builder = OptsBuilder::from_opts(base)
        .ip_or_hostname(host.to_string())
        .tcp_port(port)
        .user(Some(user))
        .pass(password)
        .db_name(server.database.clone())
        .socket(socket)
        // `UPDATE`'s count is of the rows it found, so an edit that sets a
        // value a row already has still counts that row.
        .client_found_rows(true)
        .connect_attributes(HashMap::from([(
            "program_name".to_string(),
            "WEEP".to_string(),
        )]));
    if !prefer_socket {
        // The host the user named, not a socket the server says it also has.
        builder = builder.prefer_socket(false);
    }
    Ok(builder.into())
}

/// The crate's TLS options for a mode: the CA file's or the system's roots
/// where the mode verifies, the client's certificate and key, and the name
/// checked: the host the connection names (through a tunnel too), or for
/// `verify-ca` one the certificate holds, as [`crate::tls::probe`] found.
fn ssl_opts(tls: &Tls, dialled: &str, names: &[String]) -> Result<SslOpts, Error> {
    crate::tls::install_default_provider();
    let mut ssl = SslOpts::default();
    // Read here first, for this module's words about a missing or an
    // encrypted file.
    tls.identity()?;
    if let (Some(cert), Some(key)) = (&tls.cert, &tls.key) {
        ssl = ssl.with_client_identity(Some(ClientIdentity::new(
            cert.clone().into(),
            key.clone().into(),
        )));
    }
    if tls.mode.verifies() {
        let roots = match &tls.ca {
            Some(ca) => vec![ca.clone().into()],
            None => crate::tls::system_roots()?
                .into_iter()
                .map(|cert| cert.to_vec().into())
                .collect(),
        };
        ssl = ssl.with_root_certs(roots).with_disable_built_in_roots(true);
        let name = names.iter().find(|name| !name.is_empty()).map(|name| {
            // A wildcard's name: any name it stands for.
            match name.strip_prefix("*.") {
                Some(rest) => format!("weep.{rest}"),
                None => name.clone(),
            }
        });
        if tls.mode == crate::connections::SslMode::VerifyCa {
            if let Some(name) = name {
                return Ok(ssl.with_danger_tls_hostname_override(Some(name)));
            }
        }
    } else {
        ssl = ssl.with_danger_accept_invalid_certs(true);
    }
    if dialled != tls.name {
        ssl = ssl.with_danger_tls_hostname_override(Some(tls.name.clone()));
    }
    Ok(ssl)
}

/// A connection of its own that stops what the connection `id` runs.
async fn kill(opts: &Opts, id: u32) {
    if let Ok(Ok(mut conn)) = tokio::time::timeout(CONNECT_TIMEOUT, Conn::new(opts.clone())).await {
        let _ = conn.query_drop(format!("KILL QUERY {id}")).await;
        let _ = conn.disconnect().await;
    }
}

/// The connection and what goes with it, shared with the open [`Stream`].
struct Shared {
    runtime: Runtime,
    conn: Conn,
    opts: Opts,
    /// The second connection that stops a read once its page is full.
    killer: Option<Conn>,
    notices: Vec<Notice>,
    /// Why the connection is of no more use, once it is.
    lost: Option<String>,
    /// The stream whose result is open on the connection, and whether its
    /// reader dropped it before its end.
    open: Option<(u64, bool)>,
    next_stream: u64,
}

impl Shared {
    /// Stops `id`'s statement through the second connection.
    async fn stop(killer: &mut Option<Conn>, opts: &Opts, id: u32) {
        if killer.is_none() {
            if let Ok(Ok(conn)) =
                tokio::time::timeout(CONNECT_TIMEOUT, Conn::new(opts.clone())).await
            {
                *killer = Some(conn);
            }
        }
        if let Some(conn) = killer {
            if conn.query_drop(format!("KILL QUERY {id}")).await.is_err() {
                *killer = None;
            }
        }
    }

    /// Ends a result left open on the connection: one its stream dropped is
    /// stopped first. Its rows are dropped.
    fn settle(&mut self) {
        let Some((_, abandoned)) = self.open.take() else {
            return;
        };
        let id = self.conn.id();
        let Shared {
            runtime,
            conn,
            opts,
            killer,
            ..
        } = self;
        let result = runtime.block_on(async {
            if abandoned {
                Shared::stop(killer, opts, id).await;
            }
            QueryResult::<'_, 'static, TextProtocol>::new(&mut *conn)
                .drop_result()
                .await
        });
        if let Err(e) = result {
            self.note(&e);
        }
    }

    /// Keeps why the connection broke, where an error broke it.
    fn note(&mut self, e: &mysql_async::Error) {
        if breaks(e) || self.conn.is_disconnected() {
            self.lost.get_or_insert_with(|| e.to_string());
        }
    }

    fn fail(&mut self, e: mysql_async::Error, sql: &str) -> Error {
        self.note(&e);
        error(e, sql)
    }

    /// The warnings of the last statement as notices, where it had some.
    fn warnings(&mut self) {
        if self.conn.get_warnings() == 0 || self.lost.is_some() {
            return;
        }
        let Shared { runtime, conn, .. } = self;
        let rows: Result<Vec<(String, u32, String)>, _> =
            runtime.block_on(conn.query("SHOW WARNINGS"));
        if let Ok(rows) = rows {
            self.notices
                .extend(rows.into_iter().map(|(level, code, message)| Notice {
                    severity: level.to_uppercase(),
                    message,
                    code: Some(code.to_string()),
                    ..Notice::default()
                }));
        }
    }

    fn batch(&mut self, sql: &str) -> Result<(), Error> {
        self.settle();
        let Shared { runtime, conn, .. } = self;
        let result = runtime.block_on(conn.query_drop(sql));
        result.map_err(|e| self.fail(e, sql))
    }

    /// A catalog query's rows, every value as text.
    fn rows(&mut self, sql: &str) -> Result<Vec<Row>, Error> {
        self.settle();
        let Shared { runtime, conn, .. } = self;
        let result: Result<Vec<mysql_async::Row>, _> = runtime.block_on(conn.query(sql));
        let rows = result.map_err(|e| self.fail(e, sql))?;
        Ok(rows
            .iter()
            .map(|row| {
                (0..row.len())
                    .map(|index| match row.as_ref(index) {
                        Some(mysql_async::Value::Bytes(bytes)) => {
                            Some(String::from_utf8_lossy(bytes).into_owned())
                        }
                        Some(mysql_async::Value::NULL) | None => None,
                        Some(other) => Some(other.as_sql(true)),
                    })
                    .collect()
            })
            .collect())
    }
}

/// What a statement started with [`Mysql::start`] gave.
pub enum Started {
    /// Rows: the columns, and the stream to read them from.
    Rows(Vec<Column>, Stream),
    Did(Outcome),
}

/// A result open on the connection, read a page at a time.
pub struct Stream {
    shared: Arc<Mutex<Shared>>,
    token: u64,
    reads: Vec<Read>,
}

fn lock(shared: &Mutex<Shared>) -> MutexGuard<'_, Shared> {
    shared
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

impl Stream {
    /// Up to `count` more rows; fewer once the result ends.
    pub fn next(&mut self, count: usize) -> Result<Vec<Vec<Value>>, Error> {
        let mut shared = lock(&self.shared);
        if shared.open.map(|(token, _)| token) != Some(self.token) {
            return Err(Error::new(CLOSED_RESULT));
        }
        let reads = &self.reads;
        let Shared { runtime, conn, .. } = &mut *shared;
        let read = runtime.block_on(async {
            let mut result = QueryResult::<'_, 'static, TextProtocol>::new(&mut *conn);
            let mut rows = Vec::new();
            while rows.len() < count {
                // `next` reads on in the result set the connection has
                // open, and returns none at its end.
                match result.next().await? {
                    Some(found) => rows.push(row(&found, reads)),
                    None => {
                        result.drop_result().await?;
                        return Ok((rows, true));
                    }
                }
            }
            Ok::<_, mysql_async::Error>((rows, false))
        });
        match read {
            Ok((rows, ended)) => {
                if ended {
                    shared.open = None;
                    shared.warnings();
                }
                Ok(rows)
            }
            Err(e) => {
                shared.open = None;
                Err(shared.fail(e, ""))
            }
        }
    }
}

impl Drop for Stream {
    fn drop(&mut self) {
        let mut shared = lock(&self.shared);
        if let Some((token, abandoned)) = &mut shared.open {
            if *token == self.token {
                *abandoned = true;
            }
        }
    }
}

pub struct Mysql {
    shared: Arc<Mutex<Shared>>,
    /// The connection's id, which `KILL QUERY` names.
    id: u32,
    mariadb: bool,
    /// `VERSION()`'s answer.
    version: String,
    /// The encryption's protocol (`TLS 1.3`), where the session is
    /// encrypted.
    tls: Option<String>,
}

impl Mysql {
    pub fn open(
        target: &Target,
        options: &Options,
        credentials: &Credentials,
    ) -> Result<Mysql, Error> {
        let Target::Server(server) = target else {
            return Err(Error::new("MySQL is a server, not a file"));
        };
        let user = server.user.clone().or_else(os_user).ok_or_else(|| Error {
            message: "the connection names no user".to_string(),
            kind: ErrorKind::Auth,
            ..Error::default()
        })?;
        let password = match credentials.auth {
            Auth::Password => credentials.password,
            Auth::None => None,
            Auth::Pgpass => {
                return Err(Error::new(
                    "`pgpass` is PostgreSQL's password file: choose a password or none",
                ))
            }
        };
        let plain = opts(server, &user, password)?;
        let runtime = runtime()?;
        let (host, port) = server.dial();
        let place = match plain.socket() {
            Some(socket) => socket.to_string(),
            None => format!("{}:{}", server.host, server.port),
        };
        // A Unix socket is never encrypted, as the client has it.
        let tls = Tls::of(server);
        let tries: &[Try] = if plain.socket().is_some() {
            &[Try::Plain]
        } else {
            tls.tries()
        };
        let refused = || {
            Error::new(format!(
                "the server at {place} does not take encrypted connections (it has no \
                 certificate, or `ssl` is off): give it one, or choose PREFERRED or DISABLED"
            ))
        };
        // A mode that checks the certificate checks it in a handshake of
        // its own first.
        let mut names = Vec::new();
        if tries.contains(&Try::Encrypted) && tls.mode.verifies() {
            let probed = runtime.block_on(async {
                match tokio::time::timeout(CONNECT_TIMEOUT, crate::tls::probe(&tls, host, port))
                    .await
                {
                    Ok(probed) => probed,
                    Err(_) => Err(Error::new(format!(
                        "error connecting to server at {place}: timed out"
                    ))),
                }
            })?;
            if probed.refused {
                return Err(refused());
            }
            names = probed.names;
        }
        let mut failed = None;
        let mut opened = None;
        for (at, way) in tries.iter().enumerate() {
            let last = at + 1 == tries.len();
            let opts: Opts = match way {
                Try::Plain => plain.clone(),
                Try::Encrypted => OptsBuilder::from_opts(plain.clone())
                    .ssl_opts(ssl_opts(&tls, host, &names)?)
                    .into(),
            };
            let attempt = runtime.block_on(async {
                tokio::time::timeout(CONNECT_TIMEOUT, Conn::new(opts.clone())).await
            });
            let e = match attempt {
                Ok(Ok(conn)) => {
                    opened = Some((conn, opts, *way == Try::Encrypted));
                    break;
                }
                Err(_) => {
                    failed = Some(Error::new(format!(
                        "error connecting to server at {place}: timed out"
                    )));
                    break;
                }
                Ok(Err(e)) => e,
            };
            let no_tls = matches!(
                e,
                mysql_async::Error::Driver(mysql_async::DriverError::NoClientSslFlagFromServer)
            );
            let words = tls.explain(&e);
            // `allow`: a server that wants encryption refuses the clear
            // (MySQL's 3159, or an account made `REQUIRE SSL`: 1045).
            let wants_tls = matches!(&e, mysql_async::Error::Server(server)
                if server.code == 3159 || server.code == 1045);
            let may_retry = match way {
                Try::Encrypted => !tls.required() && (no_tls || words.is_some()),
                Try::Plain => wants_tls,
            };
            failed = Some(match e {
                _ if no_tls => refused(),
                mysql_async::Error::Server(server) => {
                    let mut e = error(mysql_async::Error::Server(server), "");
                    // An account made `REQUIRE X509` refuses a connection
                    // without a client certificate in the same words as a
                    // wrong password.
                    if e.code.as_deref() == Some("1045")
                        && *way == Try::Encrypted
                        && tls.cert.is_none()
                    {
                        e.message.push_str(
                            " (or the account asks for a client certificate: name it and its \
                             key, `ssl.cert` and `ssl.key`)",
                        );
                    }
                    e
                }
                e => Error::new(match words {
                    Some(words) => words,
                    None => format!("error connecting to server at {place}: {e}"),
                }),
            });
            if last || !may_retry {
                break;
            }
        }
        let Some((conn, opts, encrypted)) = opened else {
            return Err(failed.unwrap_or_else(|| Error::new("no connection was made")));
        };
        let id = conn.id();
        let mut session = Mysql {
            shared: Arc::new(Mutex::new(Shared {
                runtime,
                conn,
                opts,
                killer: None,
                notices: Vec::new(),
                lost: None,
                open: None,
                next_stream: 0,
            })),
            id,
            mariadb: false,
            version: String::new(),
            tls: None,
        };
        let version = session
            .rows("SELECT VERSION()")?
            .first()
            .and_then(|row| text(row, 0))
            .unwrap_or_default();
        session.mariadb = version.contains("MariaDB");
        session.version = version;
        if encrypted {
            // `TLSv1.3`, as the server says it.
            let said = session
                .rows("SHOW SESSION STATUS LIKE 'Ssl_version'")?
                .first()
                .and_then(|row| text(row, 1))
                .unwrap_or_default();
            session.tls = Some(match said.strip_prefix("TLSv") {
                Some(number) => format!("TLS {number}"),
                None if said.is_empty() => "TLS".to_string(),
                None => said,
            });
        }
        let mut setup = Vec::new();
        if options.read_only {
            setup.push("SET SESSION TRANSACTION READ ONLY".to_string());
        }
        let level = match options.isolation {
            Isolation::Default => None,
            Isolation::ReadUncommitted => Some("READ UNCOMMITTED"),
            Isolation::ReadCommitted => Some("READ COMMITTED"),
            Isolation::RepeatableRead => Some("REPEATABLE READ"),
            Isolation::Serializable => Some("SERIALIZABLE"),
        };
        if let Some(level) = level {
            setup.push(format!("SET SESSION TRANSACTION ISOLATION LEVEL {level}"));
        }
        if let Some(zone) = options.time_zone.as_deref().filter(|zone| !zone.is_empty()) {
            setup.push(format!("SET time_zone = {}", literal(zone)));
        }
        for statement in setup {
            session.batch(&statement)?;
        }
        if let Some(statement) = &options.startup_script {
            session.batch(statement)?;
        }
        Ok(session)
    }

    fn lock(&self) -> MutexGuard<'_, Shared> {
        lock(&self.shared)
    }

    /// MariaDB where the server says so, else MySQL.
    pub fn driver(&self) -> crate::connections::Driver {
        if self.mariadb {
            crate::connections::Driver::Mariadb
        } else {
            crate::connections::Driver::Mysql
        }
    }

    pub fn batch(&mut self, sql: &str) -> Result<(), Error> {
        self.lock().batch(sql)
    }

    /// A catalog query's rows, every value as text.
    pub(crate) fn rows(&mut self, sql: &str) -> Result<Vec<Row>, Error> {
        self.lock().rows(sql)
    }

    pub fn notices(&mut self) -> Vec<Notice> {
        std::mem::take(&mut self.lock().notices)
    }

    pub fn info(&mut self) -> Result<ServerInfo, Error> {
        // `11.4.5-MariaDB-log`, `8.4.3`: the number is enough.
        let number = self.version.split('-').next().unwrap_or_default();
        Ok(ServerInfo {
            product: if self.mariadb { "MariaDB" } else { "MySQL" }.to_string(),
            version: number.to_string(),
            tls: self.tls.clone(),
            tunnel: None,
        })
    }

    pub fn ping(&mut self) -> Result<(), Error> {
        let mut shared = self.lock();
        shared.settle();
        let Shared { runtime, conn, .. } = &mut *shared;
        let result = runtime.block_on(conn.ping());
        result.map_err(|e| shared.fail(e, ""))
    }

    /// Whether the connection is gone, with the words why.
    pub fn lost(&self) -> Option<Error> {
        let shared = self.lock();
        if let Some(why) = &shared.lost {
            return Some(Error::new(why.clone()));
        }
        shared
            .conn
            .is_disconnected()
            .then(|| Error::new("the server closed the connection"))
    }

    /// Whether a transaction is open, as the server's last OK packet says.
    pub fn in_transaction(&mut self) -> bool {
        let mut shared = self.lock();
        if shared.conn.last_ok_packet().is_none() && shared.lost.is_none() {
            // An error's packet carries no status: ask with a statement
            // that does nothing.
            let _ = shared.batch("DO 0");
        }
        shared.conn.last_ok_packet().is_some_and(|ok| {
            ok.status_flags()
                .contains(StatusFlags::SERVER_STATUS_IN_TRANS)
        })
    }

    /// `KILL QUERY` on a connection of its own, on a thread of its own.
    pub fn canceller(&self) -> Canceller {
        let opts = self.lock().opts.clone();
        let id = self.id;
        Canceller(Arc::new(move || {
            let opts = opts.clone();
            std::thread::spawn(move || {
                if let Ok(runtime) = runtime() {
                    runtime.block_on(kill(&opts, id));
                }
            });
        }))
    }

    /// Runs a statement and keeps its first `limit` rows. A statement that
    /// only reads is stopped once the page is full.
    pub fn run(&mut self, sql: &str, limit: usize) -> Result<Outcome, Error> {
        let cut = only_reads(sql);
        let id = self.id;
        let mut shared = self.lock();
        shared.settle();
        let Shared {
            runtime,
            conn,
            opts,
            killer,
            ..
        } = &mut *shared;
        let ran = runtime.block_on(async {
            let mut result = conn.query_iter(sql).await?;
            let described = result.columns().filter(|columns| !columns.is_empty());
            let Some(described) = described else {
                let changed = result.affected_rows();
                result.drop_result().await?;
                return Ok((None, Vec::new(), false, changed));
            };
            let reads: Vec<Read> = described.iter().map(read_of).collect();
            let mut rows = Vec::new();
            let mut more = false;
            while let Some(found) = result.next().await? {
                if rows.len() < limit {
                    rows.push(row(&found, &reads));
                } else {
                    more = true;
                    break;
                }
            }
            if more && cut {
                Shared::stop(killer, opts, id).await;
            }
            match result.drop_result().await {
                Err(e) if !(more && cut && is_interrupted(&e)) => return Err(e),
                _ => {}
            }
            Ok((Some(described), rows, more, 0))
        });
        let (described, rows, more, changed) = ran.map_err(|e| shared.fail(e, sql))?;
        if !(more && cut) {
            shared.warnings();
        }
        Ok(match described {
            Some(described) => Outcome::Rows(ResultSet {
                columns: columns(&described),
                rows,
                more,
            }),
            None if changes_rows(sql) => Outcome::Changed(changed),
            None => Outcome::Done,
        })
    }

    /// Runs a statement whose rows are read later, a page at a time, from
    /// the [`Stream`] it gives. The connection runs nothing else until the
    /// stream ends (or is dropped, its rest then dropped too).
    pub fn start(&mut self, sql: &str) -> Result<Started, Error> {
        let mut shared = self.lock();
        shared.settle();
        let Shared { runtime, conn, .. } = &mut *shared;
        let started = runtime.block_on(async {
            let result = conn.query_iter(sql).await?;
            match result.columns().filter(|columns| !columns.is_empty()) {
                Some(described) => Ok(Ok(described)),
                None => {
                    let changed = result.affected_rows();
                    result.drop_result().await?;
                    Ok(Err(changed))
                }
            }
        });
        match started.map_err(|e| shared.fail(e, sql))? {
            Ok(described) => {
                shared.next_stream += 1;
                let token = shared.next_stream;
                shared.open = Some((token, false));
                drop(shared);
                Ok(Started::Rows(
                    columns(&described),
                    Stream {
                        shared: self.shared.clone(),
                        token,
                        reads: described.iter().map(read_of).collect(),
                    },
                ))
            }
            Err(changed) => {
                shared.warnings();
                Ok(Started::Did(if changes_rows(sql) {
                    Outcome::Changed(changed)
                } else {
                    Outcome::Done
                }))
            }
        }
    }

    /// The catalog from `information_schema`, a statement per kind of
    /// object over all the databases to load. With none chosen that is the
    /// connection's database. MySQL's databases are the catalog's schemas,
    /// with no level above them.
    pub fn introspect(&mut self, keys: &[String]) -> Result<Catalog, Error> {
        let mut schemas: Vec<Schema> = self
            .rows(
                "SELECT SCHEMA_NAME, SCHEMA_NAME = DATABASE() \
                 FROM information_schema.SCHEMATA ORDER BY SCHEMA_NAME",
            )?
            .iter()
            .map(|row| {
                let mut schema = Schema {
                    name: name(row, 0),
                    current: flag(row, 1),
                    ..Schema::default()
                };
                schema.system = SYSTEM.contains(&schema.name.to_lowercase().as_str());
                schema.loaded = chosen(keys, &schema, schema.current);
                schema
            })
            .collect();
        let wanted: Vec<String> = schemas
            .iter()
            .filter(|schema| schema.loaded)
            .map(|schema| literal(&schema.name))
            .collect();
        if wanted.is_empty() {
            return Ok(Catalog { schemas });
        }
        let within = |column: &str| format!("{column} IN ({})", wanted.join(", "));
        fn place<'a>(schemas: &'a mut [Schema], row: &Row) -> Option<&'a mut Schema> {
            let wanted = name(row, 0);
            schemas.iter_mut().find(|schema| schema.name == wanted)
        }
        fn table<'a>(schemas: &'a mut [Schema], row: &Row) -> Option<&'a mut Table> {
            let wanted = name(row, 1);
            place(schemas, row)?
                .tables
                .iter_mut()
                .find(|table| table.name == wanted)
        }
        let quote = |name: &str| format!("`{}`", name.replace('`', "``"));

        for row in self.rows(&format!(
            "SELECT t.TABLE_SCHEMA, t.TABLE_NAME, t.TABLE_TYPE, t.TABLE_COMMENT, \
             v.VIEW_DEFINITION \
             FROM information_schema.TABLES t \
             LEFT JOIN information_schema.VIEWS v \
               ON v.TABLE_SCHEMA = t.TABLE_SCHEMA AND v.TABLE_NAME = t.TABLE_NAME \
             WHERE {} ORDER BY t.TABLE_SCHEMA, t.TABLE_NAME",
            within("t.TABLE_SCHEMA")
        ))? {
            let Some(schema) = place(&mut schemas, &row) else {
                continue;
            };
            let kind = name(&row, 2);
            if kind == "SEQUENCE" {
                schema.sequences.push(name(&row, 1));
                continue;
            }
            let view = kind.contains("VIEW");
            schema.tables.push(Table {
                name: name(&row, 1),
                kind: if view {
                    TableKind::View
                } else {
                    TableKind::Table
                },
                system: kind == "SYSTEM VIEW",
                // A view's comment is the word `VIEW`.
                comment: text(&row, 3).filter(|comment| !comment.is_empty() && !view),
                source: text(&row, 4).filter(|_| view),
                ..Table::default()
            });
        }

        for row in self.rows(&format!(
            "SELECT TABLE_SCHEMA, TABLE_NAME, COLUMN_NAME, COLUMN_TYPE, IS_NULLABLE = 'NO', \
             COLUMN_DEFAULT, EXTRA, COLUMN_COMMENT, GENERATION_EXPRESSION, DATA_TYPE \
             FROM information_schema.COLUMNS \
             WHERE {} ORDER BY TABLE_SCHEMA, TABLE_NAME, ORDINAL_POSITION",
            within("TABLE_SCHEMA")
        ))? {
            let mariadb = self.mariadb;
            let Some(table) = table(&mut schemas, &row) else {
                continue;
            };
            let generation = text(&row, 8).filter(|expression| !expression.is_empty());
            let extra = name(&row, 6);
            table.columns.push(crate::catalog::Column {
                name: name(&row, 2),
                type_name: name(&row, 3),
                not_null: flag(&row, 4),
                default: match &generation {
                    // A generated column's expression is kept where a
                    // default's is.
                    Some(expression) => Some(expression.clone()),
                    None => default(text(&row, 5), &extra, &name(&row, 9), mariadb),
                },
                generated: generation.is_some(),
                comment: text(&row, 7).filter(|comment| !comment.is_empty()),
            });
        }

        // A row per key and column, the primary key first.
        let mut last = None;
        for row in self.rows(&format!(
            "SELECT k.TABLE_SCHEMA, k.TABLE_NAME, k.CONSTRAINT_NAME, c.CONSTRAINT_TYPE, \
             k.COLUMN_NAME, k.REFERENCED_TABLE_SCHEMA, k.REFERENCED_TABLE_NAME, \
             k.REFERENCED_COLUMN_NAME, r.UPDATE_RULE, r.DELETE_RULE \
             FROM information_schema.KEY_COLUMN_USAGE k \
             JOIN information_schema.TABLE_CONSTRAINTS c \
               ON c.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND c.TABLE_NAME = k.TABLE_NAME \
               AND c.CONSTRAINT_NAME = k.CONSTRAINT_NAME \
             LEFT JOIN information_schema.REFERENTIAL_CONSTRAINTS r \
               ON r.CONSTRAINT_SCHEMA = k.CONSTRAINT_SCHEMA AND r.TABLE_NAME = k.TABLE_NAME \
               AND r.CONSTRAINT_NAME = k.CONSTRAINT_NAME \
             WHERE {} AND c.CONSTRAINT_TYPE IN ('PRIMARY KEY', 'UNIQUE', 'FOREIGN KEY') \
             ORDER BY k.TABLE_SCHEMA, k.TABLE_NAME, c.CONSTRAINT_TYPE <> 'PRIMARY KEY', \
               k.CONSTRAINT_NAME, k.ORDINAL_POSITION",
            within("k.TABLE_SCHEMA")
        ))? {
            let id = (name(&row, 0), name(&row, 1), name(&row, 2));
            let first = last.as_ref() != Some(&id);
            last = Some(id);
            let own = name(&row, 0);
            let Some(table) = table(&mut schemas, &row) else {
                continue;
            };
            let constraint = text(&row, 2);
            let column = text(&row, 4);
            match name(&row, 3).as_str() {
                kind @ ("PRIMARY KEY" | "UNIQUE") => {
                    let primary = kind == "PRIMARY KEY";
                    if first {
                        table.keys.push(Key {
                            // Always `PRIMARY`, which no statement names.
                            name: constraint.filter(|_| !primary),
                            primary,
                            columns: Vec::new(),
                        });
                    }
                    if let Some(key) = table.keys.last_mut() {
                        key.columns.extend(column);
                    }
                }
                _ => {
                    if first {
                        table.foreign_keys.push(ForeignKey {
                            name: constraint,
                            schema: text(&row, 5).filter(|schema| *schema != own),
                            table: name(&row, 6),
                            on_update: action(text(&row, 8)),
                            on_delete: action(text(&row, 9)),
                            ..ForeignKey::default()
                        });
                    }
                    if let Some(key) = table.foreign_keys.last_mut() {
                        key.columns.extend(column);
                        key.to.extend(text(&row, 7));
                    }
                }
            }
        }

        // Checks: MySQL from 8.0.16 (by the constraint's name), MariaDB from
        // 10.2 (with the table's). An older server has none to read.
        let checks = if self.mariadb {
            format!(
                "SELECT CONSTRAINT_SCHEMA, TABLE_NAME, CONSTRAINT_NAME, CHECK_CLAUSE \
                 FROM information_schema.CHECK_CONSTRAINTS \
                 WHERE {} ORDER BY CONSTRAINT_NAME",
                within("CONSTRAINT_SCHEMA")
            )
        } else {
            format!(
                "SELECT c.TABLE_SCHEMA, c.TABLE_NAME, c.CONSTRAINT_NAME, k.CHECK_CLAUSE \
                 FROM information_schema.TABLE_CONSTRAINTS c \
                 JOIN information_schema.CHECK_CONSTRAINTS k \
                   ON k.CONSTRAINT_SCHEMA = c.CONSTRAINT_SCHEMA \
                   AND k.CONSTRAINT_NAME = c.CONSTRAINT_NAME \
                 WHERE c.CONSTRAINT_TYPE = 'CHECK' AND {} ORDER BY c.CONSTRAINT_NAME",
                within("c.TABLE_SCHEMA")
            )
        };
        match self.rows(&checks) {
            Ok(rows) => {
                for row in rows {
                    if let Some(table) = table(&mut schemas, &row) {
                        table.checks.push(Check {
                            name: text(&row, 2),
                            expression: name(&row, 3),
                        });
                    }
                }
            }
            // ER_UNKNOWN_TABLE, ER_BAD_FIELD_ERROR: an older server.
            Err(e) if matches!(e.code.as_deref(), Some("1109" | "1054")) => {}
            Err(e) => return Err(e),
        }

        // The indexes no key owns (every unique index is a key here), a row
        // per part; MySQL 8's functional parts have their expression.
        let expression = if !self.mariadb && self.version.split('.').next() >= Some("8") {
            "EXPRESSION"
        } else {
            "NULL"
        };
        let mut last = None;
        for row in self.rows(&format!(
            "SELECT TABLE_SCHEMA, TABLE_NAME, INDEX_NAME, COLUMN_NAME, SUB_PART, {expression} \
             FROM information_schema.STATISTICS \
             WHERE NON_UNIQUE = 1 AND {} \
             ORDER BY TABLE_SCHEMA, TABLE_NAME, INDEX_NAME, SEQ_IN_INDEX",
            within("TABLE_SCHEMA")
        ))? {
            let id = (name(&row, 0), name(&row, 1), name(&row, 2));
            let first = last.as_ref() != Some(&id);
            last = Some(id);
            let Some(table) = table(&mut schemas, &row) else {
                continue;
            };
            if first {
                table.indexes.push(Index {
                    name: name(&row, 2),
                    ..Index::default()
                });
            }
            let part = match (text(&row, 3), text(&row, 4), text(&row, 5)) {
                (Some(column), Some(length), _) => format!("{column}({length})"),
                (Some(column), None, _) => column,
                (None, _, Some(expression)) => expression,
                (None, _, None) => EXPRESSION.to_string(),
            };
            if let Some(index) = table.indexes.last_mut() {
                index.columns.push(part);
            }
        }

        for row in self.rows(&format!(
            "SELECT EVENT_OBJECT_SCHEMA, EVENT_OBJECT_TABLE, TRIGGER_NAME, ACTION_TIMING, \
             EVENT_MANIPULATION, ACTION_STATEMENT \
             FROM information_schema.TRIGGERS WHERE {} ORDER BY TRIGGER_NAME",
            within("EVENT_OBJECT_SCHEMA")
        ))? {
            let source = format!(
                "CREATE TRIGGER {} {} {} ON {} FOR EACH ROW {}",
                quote(&name(&row, 2)),
                name(&row, 3),
                name(&row, 4),
                quote(&name(&row, 1)),
                name(&row, 5)
            );
            if let Some(table) = table(&mut schemas, &row) {
                table.triggers.push(Trigger {
                    name: name(&row, 2),
                    source: Some(source),
                });
            }
        }

        for row in self.rows(&format!(
            "SELECT r.ROUTINE_SCHEMA, r.ROUTINE_NAME, r.ROUTINE_TYPE, \
             (SELECT GROUP_CONCAT(CONCAT_WS(' ', \
               IF(r.ROUTINE_TYPE = 'FUNCTION', NULL, p.PARAMETER_MODE), p.PARAMETER_NAME, \
               p.DTD_IDENTIFIER) ORDER BY p.ORDINAL_POSITION SEPARATOR ', ') \
              FROM information_schema.PARAMETERS p \
              WHERE p.SPECIFIC_SCHEMA = r.ROUTINE_SCHEMA AND p.SPECIFIC_NAME = r.SPECIFIC_NAME \
              AND p.ROUTINE_TYPE = r.ROUTINE_TYPE AND p.ORDINAL_POSITION > 0), \
             r.DTD_IDENTIFIER, r.ROUTINE_DEFINITION, r.ROUTINE_COMMENT \
             FROM information_schema.ROUTINES r WHERE {} ORDER BY r.ROUTINE_NAME",
            within("r.ROUTINE_SCHEMA")
        ))? {
            let Some(schema) = place(&mut schemas, &row) else {
                continue;
            };
            let kind = name(&row, 2);
            let arguments = name(&row, 3);
            let returns = text(&row, 4).filter(|_| kind != "PROCEDURE");
            // The body alone is kept; the head is put back round it.
            let source = text(&row, 5).map(|body| {
                let returns = returns
                    .as_deref()
                    .map(|returns| format!(" RETURNS {returns}"))
                    .unwrap_or_default();
                format!(
                    "CREATE {kind} {}({arguments}){returns}\n{body}",
                    quote(&name(&row, 1))
                )
            });
            schema.routines.push(Routine {
                name: name(&row, 1),
                kind: if kind == "PROCEDURE" {
                    RoutineKind::Procedure
                } else {
                    RoutineKind::Function
                },
                arguments,
                returns,
                source,
                comment: text(&row, 6).filter(|comment| !comment.is_empty()),
            });
        }
        Ok(Catalog { schemas })
    }
}

/// A column's default as an expression. MariaDB writes it so already
/// (`'abc'`, `current_timestamp()`, `NULL`); MySQL gives a literal's text
/// bare, and an expression's as written with `DEFAULT_GENERATED` in `extra`.
fn default(value: Option<String>, extra: &str, data_type: &str, mariadb: bool) -> Option<String> {
    let value = value?;
    if mariadb {
        return (value != "NULL").then_some(value);
    }
    let bare = matches!(
        data_type.to_lowercase().as_str(),
        "tinyint"
            | "smallint"
            | "mediumint"
            | "int"
            | "bigint"
            | "decimal"
            | "float"
            | "double"
            | "bit"
            | "year"
    ) || extra.contains("DEFAULT_GENERATED")
        || value.to_uppercase().starts_with("CURRENT_TIMESTAMP");
    Some(if bare { value } else { literal(&value) })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_syntax_errors_place_is_found_from_its_words() {
        let sql = "select *\nfrm t where a = 1";
        let message = "You have an error in your SQL syntax; check the manual that \
                       corresponds to your MySQL server version for the right syntax to use \
                       near 'frm t where a = 1' at line 2";
        assert_eq!(position(sql, message), Some(9));
        let message = "... to use near '' at line 1";
        assert_eq!(position("select 1 +  ", message), Some(10));
        assert_eq!(
            position("select 'é' frm", "... near 'frm' at line 1"),
            Some(11)
        );
        assert_eq!(
            position("select 1 frm t", "... near 'frm t...' at line 1"),
            Some(9)
        );
        assert_eq!(
            position("select 1", "Unknown column 'x' in 'field list'"),
            None
        );
        assert_eq!(position("select 1", "... near 'nowhere' at line 1"), None);
    }

    #[test]
    fn text_values_are_read_by_the_columns_kind() {
        let bytes = |text: &str| mysql_async::Value::Bytes(text.as_bytes().to_vec());
        assert_eq!(value(None, Read::Int), Value::Null);
        assert_eq!(
            value(Some(&mysql_async::Value::NULL), Read::Text),
            Value::Null
        );
        assert_eq!(value(Some(&bytes("-12")), Read::Int), Value::Int(-12));
        assert_eq!(
            value(Some(&bytes("18446744073709551615")), Read::Unsigned),
            Value::Number("18446744073709551615".to_string())
        );
        assert_eq!(value(Some(&bytes("7")), Read::Unsigned), Value::Int(7));
        assert_eq!(value(Some(&bytes("1.5")), Read::Float), Value::Float(1.5));
        assert_eq!(
            value(Some(&bytes("12.50")), Read::Exact),
            Value::Number("12.50".to_string())
        );
        let bits = |raw: &[u8]| mysql_async::Value::Bytes(raw.to_vec());
        assert_eq!(value(Some(&bits(&[1])), Read::Bit), Value::Bool(true));
        assert_eq!(value(Some(&bits(&[0])), Read::Bit), Value::Bool(false));
        assert_eq!(value(Some(&bits(&[1, 2])), Read::Bits), Value::Int(258));
        assert_eq!(
            value(Some(&bits(&[0, 255])), Read::Bytes),
            Value::Bytes(vec![0, 255])
        );
        assert_eq!(
            value(Some(&bytes("0000-00-00")), Read::Other),
            Value::Other("0000-00-00".to_string())
        );
        assert_eq!(
            value(Some(&bytes("a,b")), Read::Text),
            Value::Text("a,b".to_string())
        );
    }

    #[test]
    fn defaults_are_written_as_expressions() {
        assert_eq!(default(None, "", "int", false), None);
        assert_eq!(
            default(Some("0".into()), "", "int", false).as_deref(),
            Some("0")
        );
        assert_eq!(
            default(Some("it's".into()), "", "varchar", false).as_deref(),
            Some("'it''s'")
        );
        assert_eq!(
            default(
                Some("CURRENT_TIMESTAMP".into()),
                "DEFAULT_GENERATED",
                "datetime",
                false
            )
            .as_deref(),
            Some("CURRENT_TIMESTAMP")
        );
        assert_eq!(
            default(Some("'abc'".into()), "", "varchar", true).as_deref(),
            Some("'abc'")
        );
        assert_eq!(default(Some("NULL".into()), "", "varchar", true), None);
        assert_eq!(literal("a\\b"), "_utf8mb4 X'615C62'");
    }

    #[test]
    fn properties_go_through_the_crates_reader() {
        let mut server = ServerTarget {
            host: "/run/mysqld/mysqld.sock".to_string(),
            port: 3306,
            database: Some("shop".to_string()),
            ..ServerTarget::default()
        };
        let opts = opts(&server, "ann", Some("pw")).unwrap();
        assert_eq!(opts.socket(), Some("/run/mysqld/mysqld.sock"));
        assert_eq!(opts.user(), Some("ann"));
        assert_eq!(opts.db_name(), Some("shop"));
        assert!(opts.client_found_rows() && !opts.prefer_socket());
        server.host = "db".to_string();
        server
            .params
            .insert("socket".to_string(), "/tmp/my.sock".to_string());
        server
            .params
            .insert("tcp_nodelay".to_string(), "false".to_string());
        let opts = super::opts(&server, "ann", None).unwrap();
        assert_eq!(opts.socket(), Some("/tmp/my.sock"));
        assert!(!opts.tcp_nodelay());
        assert_eq!(opts.ip_or_hostname(), "db");
        server
            .params
            .insert("no_such_parameter".to_string(), "1".to_string());
        assert!(super::opts(&server, "ann", None).is_err());
    }
}
