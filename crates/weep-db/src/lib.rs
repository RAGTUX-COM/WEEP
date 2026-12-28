//! WEEP's database tools, free of gpui (`docs/roadmap.md`, the databases
//! pack). Fleet has no id, key or file for any of it, so every name here is
//! WEEP's own (`docs/weep-ids.md`).
//!
//! - [`connections`]: the connection files (a shared one for the workspace
//!   and its per-user twin, the same pair in WEEP's config folder) and what a
//!   connection resolves to for a driver.
//! - [`url`]: the URL forms a connection may be written as.
//! - [`secrets`]: where a password is kept and when it is asked for. It is
//!   never in a connection file.
//! - [`ssh`]: a server reached through an SSH tunnel, run by the system's
//!   OpenSSH client; `tls`, an encrypted connection (rustls).
//! - [`session`]: an open connection, the same for every driver (SQLite
//!   compiled in, DuckDB through its library loaded at run time, PostgreSQL,
//!   MySQL and MariaDB over their wire protocols), and the thread it lives on.
//!   [`value`] is what a statement gives back.
//! - [`library`]: DuckDB's library: found on the machine, or installed into
//!   WEEP's own folder on the user's click, and loaded.
//! - [`catalog`]: what a database holds, read from its own catalog through
//!   a session, and [`cache`], the file that keeps it between runs.
//! - [`script`]: a `.sql` text as statements, the one at the caret and what
//!   kind each is; [`log`], the console's output log; [`history`], the
//!   statements each connection ran, kept between runs (never one a
//!   password could be in).
//! - [`plan`]: a statement's query plan, read from each database's own
//!   `EXPLAIN` into one tree; [`params`], the parameters a statement asks a
//!   value for and how each gets it.
//! - [`edit`]: editing a result's rows: whether it can be, the changes
//!   pending, the statements they become and their submit.
//! - [`complete`]: completion at a caret from the catalog: what the caret
//!   is in, the tables in scope with their aliases, the items.
//! - [`inspect`]: the first inspections, only what the scope and the
//!   catalog are sure of.
//! - [`hints`]: inlay hints with the names of the columns a value, a select
//!   item or a `*` stands for, as silent as the inspections.
//! - [`ddl`]: an object's definition as SQL, read when asked; [`reveal`],
//!   the catalog object a name in a statement stands for.
//! - [`form`]: the connection form's values and the edits of the files it
//!   makes; [`transfer`], a connection through the clipboard; [`datagrip`],
//!   DataGrip's data sources read as connections.
//! - [`datafile`]: a CSV, Parquet or spreadsheet file as a table's pages;
//!   [`import`], such a file into a table of a connection; [`export`], rows
//!   written out as CSV, TSV, JSON, Markdown or SQL `INSERT`s.

pub mod cache;
pub mod catalog;
pub mod complete;
pub mod connections;
pub mod csv;
pub mod datafile;
pub mod datagrip;
pub mod ddl;
mod duck;
mod duck_api;
pub mod edit;
pub mod export;
pub mod form;
pub mod grid;
pub mod hints;
pub mod history;
pub mod import;
pub mod inspect;
pub mod library;
pub mod log;
mod mysql;
pub mod params;
mod pg;
pub mod plan;
pub mod reveal;
pub mod script;
pub mod secrets;
pub mod session;
mod sqlite;
pub mod ssh;
mod tls;
pub mod transfer;
pub mod url;
pub mod value;

pub use cache::Cached;
pub use catalog::Catalog;
pub use connections::{
    Auth, Connection, Connections, Driver, Files, Isolation, Leak, Local, LocalFile, Options,
    ServerInfo, ServerTarget, SharedFile, Ssh, SshAuth, Ssl, SslMode, SwitchSchema, Target,
    Transactions,
};
pub use secrets::{Keep, Keyring, Memory, SavePassword, Step};
pub use session::{
    Ask, Canceller, Closed, Credentials, Ended, Event, Open, Session, TransactionState, Worker,
};
pub use value::{Column, Error, ErrorKind, Notice, Origin, Outcome, ResultSet, Value};
