//! Query history (the revisit's step 11): every statement a connection ran
//! from a console, kept between runs, newest first, searchable, so it can be
//! pasted or run again.
//!
//! Kept beside the catalog's cache, under WEEP's config folder and never in
//! the workspace: a statement may hold data that does not belong in version
//! control.
//!
//! ```text
//! <config>/db-history/<root, flattened>/<key, flattened>.jsonl
//! ```
//!
//! `root` and `key` are the cache's ([`crate::cache::path`]). The file is
//! JSON lines: a header naming the root and the key (two that flatten alike
//! would share a file; it is read only by the one it names), then a
//! [`Record`] a line, oldest first. A line that does not parse is passed
//! over; a file of another version or another connection is none. A run adds
//! one line; past [`Limits`] the oldest go and the file is written again
//! whole.
//!
//! A statement a password, a key or a token could be in is never kept
//! ([`secret`], per dialect, tested). WEEP's own words for what is kept are
//! in [`outcome_words`] and [`when`].

use crate::cache::flatten;
use crate::connections::{read, write, Driver};
use crate::script::{lex, Tok};
use crate::value::{Error, ErrorKind, Outcome};
use serde::{Deserialize, Serialize};
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Raised when [`Record`]'s meaning changes, not when it only gains a field.
const VERSION: u32 = 1;

/// A statement longer than this is not kept (a pasted dump, a generated
/// script): it would crowd the file and the list. In chars.
pub const MAX_CHARS: usize = 100_000;

/// One file is read or written at a time in this process: two runs that end
/// together would otherwise each write the file whole without the other's
/// line.
static FILES: Mutex<()> = Mutex::new(());

/// What a statement gave, as the history keeps it: never its rows, and of an
/// error only its code (the database's words may quote the data).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Kept {
    /// Rows fetched; `more` where the statement had more than the page.
    Rows {
        fetched: u64,
        more: bool,
    },
    Changed(u64),
    Done,
    /// PostgreSQL's SQLSTATE, SQLite's result code name; none where the
    /// database gave no code.
    Failed {
        code: Option<String>,
    },
    Cancelled,
}

impl Kept {
    pub fn of(result: &Result<Outcome, Error>) -> Kept {
        match result {
            Ok(Outcome::Rows(rows)) => Kept::Rows {
                fetched: rows.rows.len() as u64,
                more: rows.more,
            },
            Ok(Outcome::Changed(count)) => Kept::Changed(*count),
            // A plan is not a run (the console records none).
            Ok(Outcome::Done | Outcome::Plan(_)) => Kept::Done,
            Err(error) if error.kind == ErrorKind::Cancelled => Kept::Cancelled,
            Err(error) => Kept::Failed {
                code: error.code.clone(),
            },
        }
    }

    pub fn failed(&self) -> bool {
        matches!(self, Kept::Failed { .. } | Kept::Cancelled)
    }
}

/// One statement run.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Record {
    /// When it was sent, in milliseconds since 1970.
    pub at: u64,
    /// How long it took, in milliseconds.
    pub took: u64,
    /// The text sent, whole.
    pub sql: String,
    pub outcome: Kept,
    /// The SQL file it ran from: its path in the workspace with `/`
    /// between the parts, or the whole path for a file outside it; none
    /// where it came from no file (run again from the history).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub file: Option<String>,
    /// The connection's name when it ran (the file is the connection's, by
    /// its key; the name may change since).
    #[serde(default)]
    pub connection: String,
}

fn millis(at: SystemTime) -> u64 {
    at.duration_since(UNIX_EPOCH).map_or(0, |since| {
        u64::try_from(since.as_millis()).unwrap_or(u64::MAX)
    })
}

impl Record {
    /// A run that ended at `ended`, `took` after it was sent.
    pub fn new(
        sql: &str,
        result: &Result<Outcome, Error>,
        took: Duration,
        ended: SystemTime,
        file: Option<String>,
        connection: &str,
    ) -> Record {
        Record {
            at: millis(ended.checked_sub(took).unwrap_or(ended)),
            took: u64::try_from(took.as_millis()).unwrap_or(u64::MAX),
            sql: sql.trim().to_string(),
            outcome: Kept::of(result),
            file,
            connection: connection.to_string(),
        }
    }
}

/// How a file of the workspace at `root` is named in a record.
pub fn file_name(root: &Path, file: &Path) -> String {
    match file.strip_prefix(root) {
        Ok(inside) => inside
            .components()
            .map(|part| part.as_os_str().to_string_lossy())
            .collect::<Vec<_>>()
            .join("/"),
        Err(_) => file.display().to_string(),
    }
}

/// How much a connection's history keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Limits {
    /// The newest this many runs.
    pub count: usize,
    /// None older than this.
    pub age: Duration,
}

impl Default for Limits {
    /// A thousand runs, ninety days (WEEP's own; DataGrip's history has no
    /// limit seen).
    fn default() -> Limits {
        Limits {
            count: 1_000,
            age: Duration::from_secs(90 * 24 * 60 * 60),
        }
    }
}

impl Limits {
    /// How far past `count` a file grows before it is cut back to it, so a
    /// full history is not written whole at every run.
    fn slack(&self) -> usize {
        (self.count / 10).max(1)
    }
}

/// Where a connection's history is kept.
pub fn path(config_dir: &Path, root: &Path, key: &str) -> PathBuf {
    config_dir
        .join("db-history")
        .join(flatten(&root.display().to_string()))
        .join(format!("{}.jsonl", flatten(key)))
}

#[derive(Debug, PartialEq, Eq, Serialize, Deserialize)]
struct Header {
    version: u32,
    root: String,
    key: String,
}

impl Header {
    fn new(root: &Path, key: &str) -> Header {
        Header {
            version: VERSION,
            root: root.display().to_string(),
            key: key.to_string(),
        }
    }
}

/// A connection's history, oldest first.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct History {
    pub records: Vec<Record>,
}

/// What [`History::recent`] is asked for.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Query {
    /// Words each kept statement must hold, case aside, in any order; empty
    /// for all.
    pub text: String,
    /// At most this many; 0 for all.
    pub limit: usize,
    /// One row per statement text, its newest run (DataGrip's history
    /// merges a statement run again).
    pub distinct: bool,
}

/// Whether `sql` holds every word of `filter`, case aside.
pub fn matches(sql: &str, filter: &str) -> bool {
    let sql = sql.to_lowercase();
    filter
        .split_whitespace()
        .all(|word| sql.contains(&word.to_lowercase()))
}

impl History {
    /// The text of a history file, header and all; none where it is of
    /// another version or connection.
    fn parse(text: &str, root: &Path, key: &str) -> Option<History> {
        let mut lines = text.lines();
        let header: Header = serde_json::from_str(lines.next()?).ok()?;
        if header != Header::new(root, key) {
            return None;
        }
        let records = lines
            .filter(|line| !line.trim().is_empty())
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect();
        Some(History { records })
    }

    fn text(&self, root: &Path, key: &str) -> Result<String, String> {
        let mut text = serde_json::to_string(&Header::new(root, key)).map_err(|e| e.to_string())?;
        text.push('\n');
        for record in &self.records {
            text.push_str(&serde_json::to_string(record).map_err(|e| e.to_string())?);
            text.push('\n');
        }
        Ok(text)
    }

    /// A connection's history; empty where there is none or it cannot be
    /// read.
    pub fn load(config_dir: &Path, root: &Path, key: &str) -> History {
        let _lock = FILES.lock().unwrap_or_else(|e| e.into_inner());
        read(&path(config_dir, root, key))
            .ok()
            .flatten()
            .and_then(|text| History::parse(&text, root, key))
            .unwrap_or_default()
    }

    /// Drops what `limits` keep no more, at `now`: whether any went.
    fn prune(&mut self, limits: Limits, now: SystemTime) -> bool {
        let before = self.records.len();
        let oldest = millis(now).saturating_sub(u64::try_from(limits.age.as_millis()).unwrap_or(0));
        self.records.retain(|record| record.at >= oldest);
        if self.records.len() > limits.count {
            let cut = self.records.len() - limits.count;
            self.records.drain(..cut);
        }
        self.records.len() != before
    }

    /// The runs `query` asks for, newest first.
    pub fn recent(&self, query: &Query) -> Vec<&Record> {
        let mut seen = std::collections::HashSet::new();
        let found = self
            .records
            .iter()
            .rev()
            .filter(|record| matches(&record.sql, &query.text))
            .filter(|record| !query.distinct || seen.insert(record.sql.as_str()));
        if query.limit == 0 {
            found.collect()
        } else {
            found.take(query.limit).collect()
        }
    }
}

/// Adds a run to a connection's history: a line at the file's end, or the
/// file written again whole where it was missing, another's, or past
/// `limits` (then cut back to them). A statement [`secret`] keeps from the
/// history, or one over [`MAX_CHARS`], is not added: false.
pub fn record(
    config_dir: &Path,
    root: &Path,
    key: &str,
    driver: &Driver,
    record: &Record,
    limits: Limits,
    now: SystemTime,
) -> Result<bool, String> {
    if record.sql.is_empty()
        || record.sql.chars().count() > MAX_CHARS
        || secret(&record.sql, driver)
    {
        return Ok(false);
    }
    let _lock = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let file = path(config_dir, root, key);
    let text = read(&file)?;
    let history = text
        .as_deref()
        .and_then(|text| History::parse(text, root, key));
    let oldest = millis(now).saturating_sub(u64::try_from(limits.age.as_millis()).unwrap_or(0));
    match history {
        Some(history)
            if history.records.len() < limits.count + limits.slack()
                && history
                    .records
                    .first()
                    .is_none_or(|first| first.at >= oldest) =>
        {
            let said = |e: std::io::Error| format!("{}: {e}", file.display());
            let mut line = serde_json::to_string(record).map_err(|e| e.to_string())?;
            line.push('\n');
            // A file cut short (a crash mid-line) gets its line end first;
            // the half line is then passed over on reading.
            if text.is_some_and(|text| !text.is_empty() && !text.ends_with('\n')) {
                line.insert(0, '\n');
            }
            std::fs::OpenOptions::new()
                .append(true)
                .open(&file)
                .and_then(|mut out| out.write_all(line.as_bytes()))
                .map_err(said)?;
        }
        history => {
            let mut history = history.unwrap_or_default();
            history.records.push(record.clone());
            history.prune(limits, now);
            write(&file, &history.text(root, key)?)?;
        }
    }
    Ok(true)
}

/// The recent runs of a connection, newest first, as [`History::recent`]
/// gives them: what an agent's tool asks for (the revisit's step 14).
pub fn recent(config_dir: &Path, root: &Path, key: &str, query: &Query) -> Vec<Record> {
    History::load(config_dir, root, key)
        .recent(query)
        .into_iter()
        .cloned()
        .collect()
}

/// Drops a connection's history: it was removed, or the user asked.
pub fn forget(config_dir: &Path, root: &Path, key: &str) -> Result<(), String> {
    let _lock = FILES.lock().unwrap_or_else(|e| e.into_inner());
    let path = path(config_dir, root, key);
    match std::fs::remove_file(&path) {
        Err(e) if e.kind() != std::io::ErrorKind::NotFound => {
            Err(format!("{}: {e}", path.display()))
        }
        _ => Ok(()),
    }
}

// ---- what is never kept ------------------------------------------------------

/// The words of a statement, upper case, with the token after each, and
/// the text of its strings and comments, lower case.
struct Read {
    words: Vec<String>,
    /// Each word's next token's first char (`(` for a call).
    next: Vec<Option<char>>,
    strings: Vec<String>,
}

fn read_statement(sql: &str, driver: &Driver) -> Read {
    let chars: Vec<char> = sql.chars().collect();
    let tokens = lex(&chars, driver);
    let mut read = Read {
        words: Vec::new(),
        next: Vec::new(),
        strings: Vec::new(),
    };
    for (ix, (range, tok)) in tokens.iter().enumerate() {
        let text: String = chars[range.clone()].iter().collect();
        match tok {
            Tok::Word => {
                read.words.push(text.to_uppercase());
                read.next.push(
                    tokens
                        .get(ix + 1)
                        .and_then(|(next, _)| chars.get(next.start).copied()),
                );
            }
            Tok::Comment => read.strings.push(text.to_lowercase()),
            // Strings and quoted names (`E'...'` is the only `Other` that
            // starts with a letter).
            Tok::Other
                if text
                    .chars()
                    .next()
                    .is_some_and(|c| matches!(c, '\'' | '"' | '`' | '[' | '$' | 'E' | 'e')) =>
            {
                read.strings.push(text.to_lowercase());
            }
            _ => {}
        }
    }
    read
}

/// Words of every dialect's that name a password or ask for one, wherever
/// they are: in a name, a string or a comment (`ALTER ROLE ... PASSWORD`,
/// `SET PASSWORD`, MySQL's `MASTER_PASSWORD`, a libpq `password=`, ODBC's
/// `PWD=`, a key's passphrase). A column called `password` keeps its
/// statements out too: a `WHERE password = '...'` holds one.
const SAID: [&str; 4] = ["password", "passwd", "passphrase", "pwd="];

/// A URL with a password in it: `scheme://user:secret@host`.
fn url_with_password(text: &str) -> bool {
    text.match_indices("://").any(|(at, _)| {
        let rest = &text[at + 3..];
        let authority = rest
            .split(|c: char| c == '/' || c.is_whitespace() || c == '\'' || c == '"')
            .next()
            .unwrap_or_default();
        authority
            .rsplit_once('@')
            .is_some_and(|(user, _)| user.contains(':'))
    })
}

/// SQLite (SQLCipher's and SEE's keys, which a stock SQLite answers with
/// nothing or an error, but the statement holds the key all the same):
/// `PRAGMA key`, `rekey`, `hexkey`, `hexrekey`, `textkey`, `textrekey`,
/// SEE's `activate_extensions`; `ATTACH ... KEY '...'`; a URI's `key=` or
/// `hexkey=`.
fn sqlite(read: &Read) -> bool {
    let first = read.words.first().map_or("", String::as_str);
    let pragma = first == "PRAGMA"
        && read.words.iter().skip(1).take(2).any(|word| {
            matches!(
                word.as_str(),
                "KEY"
                    | "REKEY"
                    | "HEXKEY"
                    | "HEXREKEY"
                    | "TEXTKEY"
                    | "TEXTREKEY"
                    | "ACTIVATE_EXTENSIONS"
            )
        });
    let attach = first == "ATTACH" && read.words.iter().any(|word| word == "KEY");
    let uri = read.strings.iter().any(|text| text.contains("key="));
    pragma || attach || uri
}

/// PostgreSQL: a role's password is [`SAID`]'s (`CREATE ROLE`, `CREATE
/// USER`, `ALTER ROLE`, `ALTER USER` with `PASSWORD`, a user mapping's or a
/// subscription's `password`, a `dblink` connection string); here the calls
/// that take a key or a password as an argument (pgcrypto's `crypt`,
/// `pgp_sym_*`, `pgp_pub_decrypt*`, `encrypt`, `decrypt`, `hmac`).
fn postgresql(read: &Read) -> bool {
    read.words.iter().zip(&read.next).any(|(word, next)| {
        *next == Some('(')
            && (matches!(
                word.as_str(),
                "CRYPT" | "ENCRYPT" | "DECRYPT" | "ENCRYPT_IV" | "DECRYPT_IV" | "HMAC"
            ) || word.starts_with("PGP_SYM_")
                || word.starts_with("PGP_PUB_DECRYPT"))
    })
}

/// DuckDB: `CREATE SECRET` (a cloud key, a token, a password); a setting
/// with a secret in it (`SET s3_secret_access_key`, `s3_session_token`,
/// `motherduck_token`, `azure_storage_connection_string`); an attached
/// database's `ENCRYPTION_KEY`; `PRAGMA add_parquet_key`; a token in a
/// string (`ATTACH 'md:?motherduck_token=...'`).
fn duckdb(read: &Read) -> bool {
    let first = read.words.first().map_or("", String::as_str);
    let create_secret = first == "CREATE" && read.words.iter().take(6).any(|word| word == "SECRET");
    let setting = matches!(first, "SET" | "RESET" | "PRAGMA")
        && read.words.iter().skip(1).take(3).any(|word| {
            ["SECRET", "TOKEN", "KEY", "CREDENTIAL", "CONNECTION_STRING"]
                .iter()
                .any(|part| word.contains(part))
        });
    let named = read
        .words
        .iter()
        .any(|word| matches!(word.as_str(), "ENCRYPTION_KEY" | "ADD_PARQUET_KEY"));
    let token = read
        .strings
        .iter()
        .any(|text| text.contains("token") || text.contains("secret"));
    create_secret || setting || named || token
}

/// MySQL and MariaDB (`Driver::Mysql`, `Driver::Mariadb`; the revisit's step 15):
/// `CREATE USER`, `ALTER USER` and `GRANT` with `IDENTIFIED BY` or
/// `IDENTIFIED WITH ... BY` or `AS`, and the calls that take a key
/// (`AES_ENCRYPT`, `AES_DECRYPT`, `DES_ENCRYPT`, `DES_DECRYPT`, `ENCODE`,
/// `DECODE`); `SET PASSWORD`, `MASTER_PASSWORD` and `SOURCE_PASSWORD` are
/// [`SAID`]'s.
pub fn mysql(sql: &str) -> bool {
    let read = read_statement(sql, &Driver::Mysql);
    mysql_read(&read)
}

fn mysql_read(read: &Read) -> bool {
    let identified = read
        .words
        .iter()
        .position(|word| word == "IDENTIFIED")
        .is_some_and(|at| {
            read.words[at + 1..]
                .iter()
                .any(|word| word == "BY" || word == "AS")
        });
    let call = read.words.iter().zip(&read.next).any(|(word, next)| {
        *next == Some('(')
            && matches!(
                word.as_str(),
                "AES_ENCRYPT" | "AES_DECRYPT" | "DES_ENCRYPT" | "DES_DECRYPT" | "ENCODE" | "DECODE"
            )
    });
    identified || call
}

/// Whether a password, a key or a token could be in the statement, so the
/// history never keeps it. Every dialect's words that say so
/// ([`SAID`]) and a URL with a password count everywhere; then the
/// dialect's own forms. A driver WEEP has no forms for is read with every
/// dialect's.
pub fn secret(sql: &str, driver: &Driver) -> bool {
    let lower = sql.to_lowercase();
    if SAID.iter().any(|word| lower.contains(word)) || url_with_password(&lower) {
        return true;
    }
    let read = read_statement(sql, driver);
    // No `_` arm: a driver added here must say which forms are its own.
    match driver {
        Driver::Sqlite => sqlite(&read),
        Driver::Postgresql => postgresql(&read),
        Driver::Duckdb => duckdb(&read),
        Driver::Mysql | Driver::Mariadb => mysql_read(&read),
        Driver::Other(_) => {
            sqlite(&read) || postgresql(&read) || duckdb(&read) || mysql_read(&read)
        }
    }
}

// ---- the words a row is shown in ----------------------------------------------

/// What a run gave, short: `3 rows`, `first 500 rows`, `2 changed`, `done`,
/// `failed 42P01`, `failed`, `cancelled`.
pub fn outcome_words(outcome: &Kept) -> String {
    match outcome {
        Kept::Rows {
            fetched,
            more: false,
        } => crate::log::rows(*fetched),
        Kept::Rows {
            fetched,
            more: true,
        } => format!("first {}", crate::log::rows(*fetched)),
        Kept::Changed(count) => format!("{count} changed"),
        Kept::Done => "done".to_string(),
        Kept::Failed { code: Some(code) } => format!("failed {code}"),
        Kept::Failed { code: None } => "failed".to_string(),
        Kept::Cancelled => "cancelled".to_string(),
    }
}

/// When a run was, at `utc_offset` seconds from UTC: `14:02` today,
/// `2026-12-19 14:02` before.
pub fn when(at: u64, now: SystemTime, utc_offset: i64) -> String {
    let local = |ms: u64| i64::try_from(ms).unwrap_or(i64::MAX) / 1_000 + utc_offset;
    let (then, today) = (local(at), local(millis(now)));
    let day = |secs: i64| secs.div_euclid(86_400);
    let in_day = then.rem_euclid(86_400);
    let clock = format!("{:02}:{:02}", in_day / 3_600, in_day / 60 % 60);
    if day(then) == day(today) {
        clock
    } else {
        format!("{} {clock}", crate::value::date(day(then)))
    }
}

/// A row's right side: when, how long, what it gave.
pub fn row_words(record: &Record, now: SystemTime, utc_offset: i64) -> String {
    format!(
        "{}  {}  {}",
        when(record.at, now, utc_offset),
        crate::log::duration(Duration::from_millis(record.took)),
        outcome_words(&record.outcome)
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::value::ResultSet;

    const ROOT: &str = "/work/shop";

    fn run(sql: &str, at: u64) -> Record {
        Record {
            at,
            took: 12,
            sql: sql.to_string(),
            outcome: Kept::Done,
            file: Some("q/a.sql".to_string()),
            connection: "shop".to_string(),
        }
    }

    fn now() -> SystemTime {
        UNIX_EPOCH + Duration::from_secs(1_800_000_000)
    }

    fn ms(at: SystemTime) -> u64 {
        millis(at)
    }

    fn add(config: &Path, record: &Record, limits: Limits) -> bool {
        super::record(
            config,
            Path::new(ROOT),
            "c-1",
            &Driver::Sqlite,
            record,
            limits,
            now(),
        )
        .unwrap()
    }

    #[test]
    fn a_run_is_kept_with_what_it_gave() {
        let rows = Ok(Outcome::Rows(ResultSet {
            rows: vec![Vec::new(); 3],
            more: true,
            ..ResultSet::default()
        }));
        let record = Record::new(
            "  select * from t \n",
            &rows,
            Duration::from_millis(1_500),
            now(),
            Some("a.sql".into()),
            "shop",
        );
        assert_eq!(record.at, ms(now()) - 1_500);
        assert_eq!(record.took, 1_500);
        assert_eq!(record.sql, "select * from t");
        assert_eq!(
            record.outcome,
            Kept::Rows {
                fetched: 3,
                more: true
            }
        );
        let error = Error {
            code: Some("42P01".into()),
            message: "relation \"t\" does not exist".into(),
            ..Error::default()
        };
        assert_eq!(
            Kept::of(&Err(error)),
            Kept::Failed {
                code: Some("42P01".into())
            }
        );
        let cancelled = Error {
            kind: ErrorKind::Cancelled,
            ..Error::default()
        };
        assert_eq!(Kept::of(&Err(cancelled)), Kept::Cancelled);
        assert_eq!(Kept::of(&Ok(Outcome::Changed(2))), Kept::Changed(2));
        assert_eq!(
            file_name(Path::new(ROOT), Path::new("/work/shop/q/a.sql")),
            "q/a.sql"
        );
        assert_eq!(
            file_name(Path::new(ROOT), Path::new("/tmp/b.sql")),
            "/tmp/b.sql"
        );
    }

    #[test]
    fn runs_come_back_newest_first_and_filtered_by_their_words() {
        let config = tempfile::tempdir().unwrap();
        let start = ms(now()) - 10_000;
        for (ix, sql) in [
            "select * from orders",
            "SELECT count(*) FROM customers",
            "update orders set paid = true",
            "select * from orders",
        ]
        .iter()
        .enumerate()
        {
            assert!(add(
                config.path(),
                &run(sql, start + ix as u64),
                Limits::default()
            ));
        }
        assert_eq!(
            path(config.path(), Path::new(ROOT), "c-1"),
            config.path().join("db-history/_work_shop/c-1.jsonl")
        );
        let history = History::load(config.path(), Path::new(ROOT), "c-1");
        let all: Vec<&str> = history
            .recent(&Query::default())
            .iter()
            .map(|r| r.sql.as_str())
            .collect();
        assert_eq!(
            all,
            [
                "select * from orders",
                "update orders set paid = true",
                "SELECT count(*) FROM customers",
                "select * from orders"
            ]
        );
        let query = |text: &str, limit, distinct| Query {
            text: text.to_string(),
            limit,
            distinct,
        };
        let found = |q: Query| -> Vec<u64> {
            recent(config.path(), Path::new(ROOT), "c-1", &q)
                .iter()
                .map(|r| r.at - start)
                .collect()
        };
        assert_eq!(found(query("ORDERS", 0, false)), [3, 2, 0]);
        assert_eq!(found(query("orders select", 0, false)), [3, 0]);
        assert_eq!(found(query("orders select", 0, true)), [3]);
        assert_eq!(found(query("", 2, false)), [3, 2]);
        assert_eq!(found(query("nothing", 0, false)), Vec::<u64>::new());
        // Another connection's file, or none, is no history.
        assert_eq!(
            History::load(config.path(), Path::new(ROOT), "c-2"),
            History::default()
        );
        assert_eq!(
            History::load(config.path(), Path::new("/work/other"), "c-1"),
            History::default()
        );
    }

    #[test]
    fn the_oldest_go_past_the_count_and_the_age() {
        let config = tempfile::tempdir().unwrap();
        let limits = Limits {
            count: 10,
            age: Duration::from_secs(3_600),
        };
        let start = ms(now()) - 1_000_000;
        // Ten fit, the eleventh is within the slack: appended.
        for ix in 0..11 {
            add(
                config.path(),
                &run(&format!("select {ix}"), start + ix),
                limits,
            );
        }
        let file = path(config.path(), Path::new(ROOT), "c-1");
        let lines = || std::fs::read_to_string(&file).unwrap().lines().count();
        assert_eq!(lines(), 12);
        // The twelfth is past it: cut back to ten, the newest.
        add(config.path(), &run("select 11", start + 11), limits);
        assert_eq!(lines(), 11);
        let history = History::load(config.path(), Path::new(ROOT), "c-1");
        assert_eq!(history.records.first().unwrap().sql, "select 2");
        assert_eq!(history.records.last().unwrap().sql, "select 11");

        // A run older than the age is dropped at the next write.
        let old = ms(now()) - 7_200_000;
        let config = tempfile::tempdir().unwrap();
        add(config.path(), &run("select 'old'", old), Limits::default());
        assert_eq!(
            History::load(config.path(), Path::new(ROOT), "c-1")
                .records
                .len(),
            1
        );
        add(config.path(), &run("select 'new'", ms(now())), limits);
        let history = History::load(config.path(), Path::new(ROOT), "c-1");
        assert_eq!(history.records.len(), 1);
        assert_eq!(history.records[0].sql, "select 'new'");
    }

    #[test]
    fn a_broken_line_or_file_is_passed_over() {
        let config = tempfile::tempdir().unwrap();
        add(
            config.path(),
            &run("select 1", ms(now())),
            Limits::default(),
        );
        let file = path(config.path(), Path::new(ROOT), "c-1");
        // A crash cut the last line short.
        let mut text = std::fs::read_to_string(&file).unwrap();
        text.push_str("{\"at\": 5, \"sq");
        std::fs::write(&file, &text).unwrap();
        add(
            config.path(),
            &run("select 2", ms(now())),
            Limits::default(),
        );
        let history = History::load(config.path(), Path::new(ROOT), "c-1");
        let sql: Vec<&str> = history.records.iter().map(|r| r.sql.as_str()).collect();
        assert_eq!(sql, ["select 1", "select 2"]);
        // Another version: none, and the next run starts it again.
        std::fs::write(&file, text.replace("\"version\":1", "\"version\":0")).unwrap();
        assert_eq!(
            History::load(config.path(), Path::new(ROOT), "c-1"),
            History::default()
        );
        add(
            config.path(),
            &run("select 3", ms(now())),
            Limits::default(),
        );
        assert_eq!(
            History::load(config.path(), Path::new(ROOT), "c-1")
                .records
                .len(),
            1
        );
        forget(config.path(), Path::new(ROOT), "c-1").unwrap();
        assert!(!file.exists());
        forget(config.path(), Path::new(ROOT), "c-1").unwrap();
    }

    #[test]
    fn a_secret_or_a_huge_statement_is_never_written() {
        let config = tempfile::tempdir().unwrap();
        assert!(!add(
            config.path(),
            &run("PRAGMA key = 'hunter2'", ms(now())),
            Limits::default()
        ));
        assert!(!add(
            config.path(),
            &run(&format!("select '{}'", "x".repeat(MAX_CHARS)), ms(now())),
            Limits::default()
        ));
        assert!(!path(config.path(), Path::new(ROOT), "c-1").exists());
    }

    fn kept(driver: &Driver, cases: &[&str]) {
        for sql in cases {
            assert!(!secret(sql, driver), "{} keeps {sql}", driver.id());
        }
    }

    fn not_kept(driver: &Driver, cases: &[&str]) {
        for sql in cases {
            assert!(secret(sql, driver), "{} must not keep {sql}", driver.id());
        }
    }

    const PLAIN: [&str; 6] = [
        "select * from orders where id = 1",
        "insert into users (name) values ('ann')",
        "create table keys (id integer primary key, value text)",
        "update t set token_count = 3",
        "select 'a' || 'b'",
        "-- the monthly report\nselect sum(total) from orders",
    ];

    #[test]
    fn the_words_and_urls_any_dialect_keeps_out() {
        for driver in Driver::ALL.iter().chain([&Driver::Other("mysql".into())]) {
            not_kept(
                driver,
                &[
                    "ALTER ROLE app PASSWORD 'hunter2'",
                    "select * from users where password = 'x'",
                    "select 1 -- the passwd is x",
                    "ATTACH 'postgresql://ann:hunter2@db/shop' AS pg",
                    "select dblink_connect('host=db PWD=x')",
                    "alter system set ssl_passphrase_command = 'x'",
                ],
            );
        }
        for driver in &Driver::ALL {
            kept(driver, &PLAIN);
        }
        // A URL with a user and no password is kept.
        kept(
            &Driver::Duckdb,
            &["ATTACH 'postgresql://ann@db/shop' AS pg"],
        );
    }

    #[test]
    fn postgresql_s_roles_mappings_and_keyed_calls() {
        let pg = Driver::Postgresql;
        not_kept(
            &pg,
            &[
                "CREATE USER ann WITH PASSWORD 'hunter2'",
                "create role ann login encrypted password 'md5abc'",
                "ALTER USER ann PASSWORD NULL",
                "CREATE USER MAPPING FOR ann SERVER far OPTIONS (user 'ann', password 'x')",
                "CREATE SUBSCRIPTION s CONNECTION 'host=db password=x' PUBLICATION p",
                "select crypt('hunter2', gen_salt('bf'))",
                "select pgp_sym_encrypt('data', 'key')",
                "select pgp_pub_decrypt(d, k, 'phrase') from t",
                "select hmac('data', 'key', 'sha256')",
                "select encrypt('data', 'key', 'aes')",
            ],
        );
        kept(
            &pg,
            &[
                "CREATE USER ann",
                "ALTER ROLE ann VALID UNTIL 'infinity'",
                "select crypt from t",
                "select decrypted from t",
            ],
        );
        // A dollar quote is a string: its words are read too.
        not_kept(&pg, &["select $$PASSWORD$$ is null"]);
    }

    #[test]
    fn sqlite_s_keys() {
        let lite = Driver::Sqlite;
        not_kept(
            &lite,
            &[
                "PRAGMA key = 'hunter2'",
                "pragma main.rekey = 'x'",
                "PRAGMA hexkey = \"2DD29CA8\"",
                "PRAGMA textkey = 'x'",
                "PRAGMA activate_extensions = 'see-7bb07b8d471d642e'",
                "ATTACH DATABASE 'b.db' AS b KEY 'hunter2'",
                "ATTACH 'file:b.db?hexkey=2DD29CA8' AS b",
            ],
        );
        kept(
            &lite,
            &[
                "PRAGMA table_info(keys)",
                "PRAGMA foreign_keys = ON",
                "ATTACH 'b.db' AS b",
                "select key from settings",
            ],
        );
    }

    #[test]
    fn duckdb_s_secrets_settings_and_keys() {
        let duck = Driver::Duckdb;
        not_kept(
            &duck,
            &[
                "CREATE SECRET (TYPE s3, KEY_ID 'AKIA', SECRET 'x')",
                "create or replace persistent secret s3 (type s3, provider credential_chain)",
                "SET s3_secret_access_key = 'x'",
                "set s3_session_token = 'x'",
                "SET GLOBAL motherduck_token = 'x'",
                "SET azure_storage_connection_string = 'x'",
                "ATTACH 'enc.db' AS enc (ENCRYPTION_KEY 'hunter2')",
                "PRAGMA add_parquet_key('k1', 'MDEyMzQ1Njc4OTExMjM0NQ==')",
                "ATTACH 'md:shop?motherduck_token=x'",
            ],
        );
        kept(
            &duck,
            &[
                "SET threads = 4",
                "DROP TABLE secrets_old",
                "select * from read_parquet('a.parquet')",
                "ATTACH 'shop.db' AS shop",
            ],
        );
    }

    #[test]
    fn mysql_s_forms_are_its_drivers() {
        for sql in [
            "CREATE USER 'ann'@'%' IDENTIFIED BY 'hunter2'",
            "ALTER USER ann IDENTIFIED WITH caching_sha2_password BY 'x'",
            "GRANT ALL ON shop.* TO ann IDENTIFIED BY 'x'",
            "select aes_encrypt('data', 'key')",
            "SET PASSWORD FOR ann = 'x'",
            "CHANGE MASTER TO MASTER_HOST = 'db', MASTER_PASSWORD = 'x'",
            "CHANGE REPLICATION SOURCE TO SOURCE_PASSWORD = 'x'",
        ] {
            for driver in [Driver::Mysql, Driver::Mariadb, Driver::Other("x".into())] {
                assert!(secret(sql, &driver), "{driver:?}: {sql}");
            }
        }
        // Its own lexer: a backslash escape does not end the string early,
        // a `#` comment hides nothing, a backtick name is no string.
        assert!(secret(
            r"CREATE USER 'a\'b'@'%' IDENTIFIED BY 'x' # note",
            &Driver::Mysql
        ));
        assert!(!secret("select `identified`, `by` from t", &Driver::Mysql));
        assert!(!secret(
            "select aes from t # aes_encrypt(",
            &Driver::Mariadb
        ));
        assert!(!secret("select 1", &Driver::Mysql));
        assert!(mysql("CREATE USER 'ann'@'%' IDENTIFIED BY 'hunter2'"));
        assert!(mysql("select aes_decrypt(d, 'key') from t"));
        assert!(!mysql("CREATE USER ann"));
        assert!(!mysql("select encoded from t"));
    }

    #[test]
    fn a_row_says_when_how_long_and_what() {
        let at = ms(now()) - 3_600_000;
        let mut record = run("select 1", at);
        record.took = 1_234;
        record.outcome = Kept::Rows {
            fetched: 1,
            more: false,
        };
        // 1_800_000_000 is 2027-01-15 08:00:00 UTC.
        assert_eq!(row_words(&record, now(), 0), "07:00  1.2 s  1 row");
        assert_eq!(when(at, now(), 3_600), "08:00");
        assert_eq!(when(at - 86_400_000, now(), 0), "2027-01-14 07:00");
        let words: Vec<String> = [
            Kept::Rows {
                fetched: 500,
                more: true,
            },
            Kept::Changed(2),
            Kept::Done,
            Kept::Failed {
                code: Some("42P01".into()),
            },
            Kept::Failed { code: None },
            Kept::Cancelled,
        ]
        .iter()
        .map(outcome_words)
        .collect();
        assert_eq!(
            words,
            [
                "first 500 rows",
                "2 changed",
                "done",
                "failed 42P01",
                "failed",
                "cancelled"
            ]
        );
    }
}
