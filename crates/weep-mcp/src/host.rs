//! What the server asks of the program that holds the connections: the
//! app's store of a workspace (`crates/weep/src/workspace/mcp.rs`), or in
//! the tests a host over `weep_db::Session` directly.
//!
//! Every method is called on one of the server's own threads and may block
//! until the answer is there: the app hands each to its main thread and
//! waits. None of it ever carries a password.

use crate::permission::Category;
use std::path::{Path, PathBuf};
use std::time::Duration;
use weep_db::history::{Query, Record};
use weep_db::import::{Imported, Job};
use weep_db::{Catalog, Connection, Driver, Error, Outcome, ResultSet};

/// One connection as an agent sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ConnectionSummary {
    /// What the agent names it by: its key in the workspace's file, or
    /// [`USER_PREFIX`] and its key for one of WEEP's config folder
    /// ([`agent_id`]).
    pub id: String,
    pub name: String,
    pub driver: Driver,
    /// `workspace` or `user`.
    pub scope: &'static str,
    /// Where it goes, never with a password ([`target_words`]).
    pub target: String,
    pub read_only: bool,
    /// `disconnected`, `connecting`, `connected`, or `failed: <words>`.
    pub state: String,
    /// What the database said it is, where known: `PostgreSQL 17.2`.
    pub server: Option<String>,
}

/// The prefix of a connection of WEEP's config folder in an agent's id.
pub const USER_PREFIX: &str = "user:";

/// The id an agent knows a connection by.
pub fn agent_id(user_scope: bool, key: &str) -> String {
    if user_scope {
        format!("{USER_PREFIX}{key}")
    } else {
        key.to_string()
    }
}

/// Where a connection goes, in words without a password: the file as
/// written (`:memory:`), the URL with its password cut out, or
/// `host:port/database`.
pub fn target_words(connection: &Connection) -> String {
    if let Some(url) = connection.url.as_deref().filter(|u| !u.trim().is_empty()) {
        return weep_db::url::strip_password(url).0;
    }
    if let Some(file) = &connection.file {
        return file.clone();
    }
    let host = connection.host.as_deref().unwrap_or("localhost");
    let mut out = host.to_string();
    if let Some(port) = connection.port.or_else(|| connection.driver.default_port()) {
        out.push_str(&format!(":{port}"));
    }
    if let Some(database) = &connection.database {
        out.push_str(&format!("/{database}"));
    }
    out
}

/// What a test of a connection found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Tested {
    /// The database and its version.
    pub server: String,
    pub took: Duration,
}

/// What the user is asked before a call runs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Ask {
    /// The tool's name.
    pub tool: String,
    /// The connection's name.
    pub connection: String,
    /// The categories the user's settings ask about.
    pub categories: Vec<Category>,
    /// What the call does, in a line: "Run SQL", "List the schemas".
    pub what: String,
    /// The exact SQL that is to run, where the call runs some.
    pub sql: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Allow,
    Deny,
    /// No answer before the time ran out (or the prompt went away).
    NoAnswer,
}

pub trait Host: Send + Sync {
    /// The workspace's folder: connection files and exports are inside it.
    fn root(&self) -> PathBuf;

    /// Every connection, the workspace's first.
    fn connections(&self) -> Vec<ConnectionSummary>;

    /// Connects on the side and says what answered.
    fn test(&self, id: &str) -> Result<Tested, String>;

    /// What the database holds. With `schema` (a `Schema::key`), that
    /// schema's objects are read where they are not yet; with none, the
    /// catalog known (a connect reads one where none is known).
    fn catalog(&self, id: &str, schema: Option<&str>) -> Result<Catalog, String>;

    /// Runs one statement; a result with more than `limit` rows is kept
    /// under `key` for [`Host::fetch`]. Opens the connection where it is
    /// not open (a password is asked in WEEP's own prompt).
    fn run(&self, id: &str, key: u64, sql: &str, limit: usize) -> Result<Outcome, Error>;

    /// Rows `from..from + limit` of the result kept under `key`.
    fn fetch(&self, id: &str, key: u64, from: usize, limit: usize) -> Result<ResultSet, Error>;

    /// Stops what the connection is running. False: no such connection.
    fn cancel(&self, id: &str) -> bool;

    /// Closes a kept result.
    fn discard(&self, id: &str, key: u64);

    /// Asks the user, in WEEP's window, whether the call may run; waits at
    /// most `timeout`.
    fn ask(&self, ask: &Ask, timeout: Duration) -> Answer;

    /// The workspace's connection files were written by a tool: read them
    /// again, and tell the user `note`.
    fn connections_written(&self, note: &str);

    /// The connection's recent runs as WEEP's query history keeps them
    /// (`weep_db::history::recent`), newest first. Reads a file of WEEP's
    /// own; never connects.
    fn history(&self, id: &str, query: &Query) -> Result<Vec<Record>, String>;

    /// Imports a file into a table on the connection's session (opened by
    /// a [`Host::catalog`] first), in one transaction of its own: all of it
    /// or nothing. Its progress shows where the user looks.
    fn import(&self, id: &str, job: Job) -> Result<Imported, String>;
}

/// Whether `path` is inside `root` once `..` and `.` are taken out (no
/// file system access: a path not there yet counts).
pub fn inside(root: &Path, path: &Path) -> bool {
    let mut parts: Vec<std::path::Component> = Vec::new();
    for part in path.components() {
        match part {
            std::path::Component::ParentDir => {
                if parts.pop().is_none() {
                    return false;
                }
            }
            std::path::Component::CurDir => {}
            other => parts.push(other),
        }
    }
    let clean: PathBuf = parts.iter().collect();
    clean.starts_with(root)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_target_has_no_password() {
        let url = Connection {
            url: Some("postgresql://bob:secret@db:5433/shop".into()),
            ..Connection::default()
        };
        let words = target_words(&url);
        assert!(!words.contains("secret"), "{words}");
        let host = Connection {
            driver: Driver::Postgresql,
            host: Some("db".into()),
            database: Some("shop".into()),
            ..Connection::default()
        };
        assert_eq!(target_words(&host), "db:5432/shop");
        let file = Connection {
            file: Some("data/app.db".into()),
            ..Connection::default()
        };
        assert_eq!(target_words(&file), "data/app.db");
    }

    #[test]
    fn inside_the_root_only() {
        let root = Path::new("/w");
        assert!(inside(root, Path::new("/w/out/a.csv")));
        assert!(inside(root, Path::new("/w/x/../a.csv")));
        assert!(!inside(root, Path::new("/w/../etc/a.csv")));
        assert!(!inside(root, Path::new("/elsewhere/a.csv")));
    }

    #[test]
    fn ids_of_the_two_scopes() {
        assert_eq!(agent_id(false, "abc"), "abc");
        assert_eq!(agent_id(true, "abc"), "user:abc");
    }
}
