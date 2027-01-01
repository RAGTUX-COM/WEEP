//! The connection form's logic (the revisit's step 12, decision 12 of
//! `docs/databases.md`): what the form shows per driver, its values as text
//! ([`Draft`]), what they become in a connection's row and the user's part
//! of it, and the edits of the connection files the form and the Database
//! tool make (save, move to the other pair, rename, delete, add what was
//! pasted or imported). The form itself is an editor tab in the app
//! (`crates/weep/src/connection_form.rs`); the files stay the truth.
//!
//! - **A driver is one row** of [`DRIVERS`]: whether it is a file or a
//!   server, its URL's scheme, the port a server listens on, whether libpq's
//!   `~/.pgpass` can give the password, the extensions the file picker
//!   offers. The form lists the rows in their order; every supported
//!   [`Driver`] has one (tested), so a new driver is a row here beside its
//!   `Driver` variant.
//! - **The fields or a URL**: the form edits either, and each follows the
//!   other where it can ([`Draft::set_url`], [`Draft::url_text`]). A URL
//!   never holds a password: one typed into it is cut out and handed back,
//!   for the keyring.
//! - **Only what the form shows changes**: a row's other keys (`properties`,
//!   `options` the form has no control for, the keys WEEP does not know, and
//!   those of `ssl` and `ssh` it has no control for) are kept as the file had
//!   them ([`Draft::apply`]).
//! - **Encryption and the tunnel** (a server's): the mode of the driver's own
//!   client, the CA, certificate and key files; the SSH host, port, user,
//!   the agent, a key file or a password, the local port. A URL's `sslmode`
//!   (and its kin, `connections::ssl_of_params`) is taken into the
//!   encryption's fields, so it is kept when the fields are edited away
//!   from the URL. No secret is a field here: an SSH passphrase or password
//!   is asked at the connect and kept as the connection's password is.
//! - **A hand edit shows**: [`Draft::rebase`] takes the file's new values
//!   into the fields the user has not changed.

use crate::connections::{
    resolve_path, ssl_of_params, store_path, Auth, Connection, Connections, Driver, Files, Local,
    Ssh, SshAuth, Ssl, SslMode, Transactions, MEMORY,
};
use crate::secrets::SavePassword;
use crate::url;
use std::path::Path;

/// What a driver connects to.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Shape {
    /// A file (or memory), opened in WEEP's own process.
    File,
    /// A server reached over the network.
    Server,
}

/// What the form needs of a driver.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DriverRow {
    /// `Driver::id`, DataGrip's driver id.
    pub id: &'static str,
    /// `Driver::name`, the database's own spelling.
    pub name: &'static str,
    pub shape: Shape,
    /// The scheme of the URL the form writes (`url` reads it back).
    pub scheme: &'static str,
    /// The port a server listens on when none is given.
    pub port: Option<u16>,
    /// libpq's `~/.pgpass` can give the password (`auth: pgpass`).
    pub pgpass: bool,
    /// The extensions of the driver's files, for the file picker.
    pub extensions: &'static [&'static str],
}

/// The drivers the form offers, in its order. A new driver is a row here.
pub const DRIVERS: &[DriverRow] = &[
    DriverRow {
        id: "sqlite",
        name: "SQLite",
        shape: Shape::File,
        scheme: "sqlite",
        port: None,
        pgpass: false,
        extensions: &["sqlite", "sqlite3", "db"],
    },
    DriverRow {
        id: "duckdb",
        name: "DuckDB",
        shape: Shape::File,
        scheme: "duckdb",
        port: None,
        pgpass: false,
        extensions: &["duckdb"],
    },
    DriverRow {
        id: "postgresql",
        name: "PostgreSQL",
        shape: Shape::Server,
        scheme: "postgresql",
        port: Some(5432),
        pgpass: true,
        extensions: &[],
    },
    DriverRow {
        id: "mysql.8",
        name: "MySQL",
        shape: Shape::Server,
        scheme: "mysql",
        port: Some(3306),
        pgpass: false,
        extensions: &[],
    },
    DriverRow {
        id: "mariadb",
        name: "MariaDB",
        shape: Shape::Server,
        scheme: "mariadb",
        port: Some(3306),
        pgpass: false,
        extensions: &[],
    },
];

/// A driver's row, `None` for a driver the form does not offer.
pub fn row(driver: &Driver) -> Option<&'static DriverRow> {
    DRIVERS.iter().find(|row| row.id == driver.id())
}

/// The driver a URL's scheme names among the form's rows (`postgres` is
/// PostgreSQL's too).
pub fn driver_of_scheme(scheme: &str) -> Option<Driver> {
    Driver::of_scheme(scheme).filter(|driver| row(driver).is_some())
}

/// Which pair of files a connection is kept in.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Place {
    /// The workspace's `.weep/connections.json` and its `.local` twin.
    Workspace,
    /// The pair in WEEP's config folder, for every workspace.
    User,
}

/// A control of the form, for what is wrong with it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Field {
    Name,
    Url,
    File,
    Host,
    Port,
    Database,
    User,
    AutoDisconnect,
    SslCert,
    SshHost,
    SshPort,
    SshKey,
    SshLocalPort,
}

/// What is wrong with a field.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Problem {
    pub field: Field,
    pub text: String,
}

fn problem(field: Field, text: impl Into<String>) -> Problem {
    Problem {
        field,
        text: text.into(),
    }
}

/// The form's values, as the fields hold them. No password: the app keeps
/// its field's text to itself and hands it to the keyring.
#[derive(Clone, Debug, PartialEq)]
pub struct Draft {
    pub name: String,
    pub driver: Driver,
    /// The connection is written as one `url` instead of the fields.
    pub by_url: bool,
    pub url: String,
    /// A file database's path as written: relative to the pair's folder
    /// (the workspace) or absolute.
    pub file: String,
    /// A file database in memory.
    pub memory: bool,
    pub host: String,
    pub port: String,
    pub database: String,
    pub user: String,
    pub auth: Auth,
    pub save_password: SavePassword,
    pub transactions: Transactions,
    pub read_only: bool,
    /// Seconds; empty, never.
    pub auto_disconnect: String,
    pub place: Place,
    /// The encryption's mode; `prefer` with no file is no `ssl` at all.
    pub ssl_mode: SslMode,
    /// The CA, the client's certificate and its key, as files are written.
    pub ssl_ca: String,
    pub ssl_cert: String,
    pub ssl_key: String,
    /// Through an SSH tunnel.
    pub ssh: bool,
    pub ssh_host: String,
    pub ssh_port: String,
    pub ssh_user: String,
    pub ssh_auth: SshAuth,
    pub ssh_key: String,
    /// The tunnel's local port; empty, any free one.
    pub ssh_local_port: String,
}

impl Draft {
    /// A new connection's form for `driver`, every other value the default.
    pub fn new(driver: Driver, place: Place) -> Draft {
        Draft {
            name: String::new(),
            driver,
            by_url: false,
            url: String::new(),
            file: String::new(),
            memory: false,
            host: String::new(),
            port: String::new(),
            database: String::new(),
            user: String::new(),
            auth: Auth::default(),
            save_password: SavePassword::default(),
            transactions: Transactions::default(),
            read_only: false,
            auto_disconnect: String::new(),
            place,
            ssl_mode: SslMode::Prefer,
            ssl_ca: String::new(),
            ssl_cert: String::new(),
            ssl_key: String::new(),
            ssh: false,
            ssh_host: String::new(),
            ssh_port: String::new(),
            ssh_user: String::new(),
            ssh_auth: SshAuth::default(),
            ssh_key: String::new(),
            ssh_local_port: String::new(),
        }
    }

    /// The form of a connection as its files have it.
    pub fn of(connection: &Connection, local: Option<&Local>, place: Place) -> Draft {
        let local = local.cloned().unwrap_or_default();
        let file = connection.file.clone().unwrap_or_default();
        let memory = file.trim() == MEMORY;
        let mut draft = Draft {
            name: connection.name.clone(),
            driver: connection.driver.clone(),
            by_url: false,
            url: String::new(),
            file: if memory { String::new() } else { file },
            memory,
            host: connection.host.clone().unwrap_or_default(),
            port: connection.port.map(|p| p.to_string()).unwrap_or_default(),
            database: connection.database.clone().unwrap_or_default(),
            user: local.user.clone().unwrap_or_default(),
            auth: local.auth,
            save_password: local.save_password,
            transactions: connection.options.transactions,
            read_only: connection.options.read_only,
            auto_disconnect: connection
                .options
                .auto_disconnect_seconds
                .map(|s| s.to_string())
                .unwrap_or_default(),
            place,
            ssl_mode: SslMode::Prefer,
            ssl_ca: String::new(),
            ssl_cert: String::new(),
            ssl_key: String::new(),
            ssh: connection.ssh.is_some(),
            ssh_host: String::new(),
            ssh_port: String::new(),
            ssh_user: String::new(),
            ssh_auth: SshAuth::default(),
            ssh_key: String::new(),
            ssh_local_port: String::new(),
        };
        if let Some(ssh) = &connection.ssh {
            draft.ssh_host = ssh.host.clone();
            draft.ssh_port = ssh.port.map(|p| p.to_string()).unwrap_or_default();
            draft.ssh_user = ssh.user.clone().unwrap_or_default();
            draft.ssh_auth = ssh.auth;
            draft.ssh_key = ssh.key.clone().unwrap_or_default();
            draft.ssh_local_port = ssh.local_port.map(|p| p.to_string()).unwrap_or_default();
        }
        match connection.url.as_deref().map(str::trim) {
            Some(text) if !text.is_empty() => {
                // The fields follow the URL, so a switch to them shows it;
                // the user's own name stays the per-user file's.
                let user = draft.user.clone();
                draft.set_url(text);
                if !user.is_empty() {
                    draft.user = user;
                }
                draft.by_url = true;
            }
            _ => draft.url = draft.url_text(),
        }
        // The row's `ssl` over what its URL says, field by field.
        if let Some(ssl) = &connection.ssl {
            draft.ssl_mode = ssl.mode;
            for (field, file) in [
                (&mut draft.ssl_ca, &ssl.ca),
                (&mut draft.ssl_cert, &ssl.cert),
                (&mut draft.ssl_key, &ssl.key),
            ] {
                if let Some(file) = file {
                    *field = file.clone();
                }
            }
        }
        draft
    }

    /// The driver's row (the form offers only drivers that have one).
    pub fn row(&self) -> Option<&'static DriverRow> {
        row(&self.driver)
    }

    pub fn is_file(&self) -> bool {
        self.row()
            .map_or(self.driver.is_file(), |r| r.shape == Shape::File)
    }

    /// Chooses another driver; the URL follows.
    pub fn set_driver(&mut self, driver: Driver) {
        self.driver = driver;
        self.url = self.url_text();
    }

    /// The URL the fields make, without the user (the per-user file's) and
    /// never with a password.
    pub fn url_text(&self) -> String {
        let scheme = self
            .row()
            .map(|r| r.scheme)
            .unwrap_or_else(|| self.driver.id());
        if self.is_file() {
            let path = if self.memory {
                MEMORY
            } else {
                self.file.trim()
            };
            return format!("{scheme}:{path}");
        }
        let host = self.host.trim();
        let host = if host.contains(':') {
            format!("[{host}]")
        } else {
            encode(host)
        };
        let mut out = format!("{scheme}://{host}");
        let port = self.port.trim();
        if !port.is_empty() {
            out.push(':');
            out.push_str(port);
        }
        let database = self.database.trim();
        if !database.is_empty() {
            out.push('/');
            out.push_str(&encode(database));
        }
        out
    }

    /// The URL field's text: kept (without a password), and where it
    /// parses, the driver and the fields follow it. Returns the password
    /// the text held, for the password field.
    pub fn set_url(&mut self, text: &str) -> Option<String> {
        let (clean, password) = url::strip_password(text);
        self.url = clean;
        let Ok(parts) = url::parse(&self.url) else {
            return password;
        };
        let Some(driver) = driver_of_scheme(&parts.scheme) else {
            return password;
        };
        self.driver = driver;
        if self.is_file() {
            let path = parts.path.trim();
            self.memory = path.is_empty() || path == MEMORY;
            self.file = if self.memory {
                String::new()
            } else {
                path.to_string()
            };
        } else {
            self.host = parts.host.unwrap_or_default();
            self.port = parts.port.map(|p| p.to_string()).unwrap_or_default();
            self.database = parts.database.unwrap_or_default();
            if let Some(user) = parts.user.or_else(|| parts.params.get("user").cloned()) {
                self.user = user;
            }
            // `sslmode` and its kin become the encryption's fields.
            let mut params = parts.params;
            if let Ok(Some(ssl)) = ssl_of_params(&mut params) {
                self.ssl_mode = ssl.mode;
                self.ssl_ca = ssl.ca.unwrap_or_default();
                self.ssl_cert = ssl.cert.unwrap_or_default();
                self.ssl_key = ssl.key.unwrap_or_default();
            }
        }
        password
    }

    /// A field changed: the URL follows the fields, unless the URL already
    /// says the same (its parameters are kept then).
    pub fn fields_changed(&mut self) {
        let mut probe = self.clone();
        probe.set_url(&self.url);
        let parses = url::parse(&self.url)
            .ok()
            .and_then(|parts| driver_of_scheme(&parts.scheme))
            .is_some();
        let same = parses
            && probe.driver == self.driver
            && probe.file == self.file
            && probe.memory == self.memory
            && probe.host == self.host
            && probe.port == self.port
            && probe.database == self.database;
        if !same {
            self.url = self.url_text();
        }
    }

    /// Switches between the fields and the URL; each starts from the other.
    pub fn set_by_url(&mut self, by_url: bool) {
        if by_url == self.by_url {
            return;
        }
        if by_url {
            self.fields_changed();
        } else {
            let url = self.url.clone();
            let user = self.user.clone();
            self.set_url(&url);
            if !user.is_empty() {
                self.user = user;
            }
        }
        self.by_url = by_url;
    }

    /// What is wrong with the values, a line per field.
    pub fn check(&self) -> Vec<Problem> {
        let mut out = Vec::new();
        if self.row().is_none() {
            out.push(problem(
                Field::Name,
                format!("WEEP has no driver for `{}`", self.driver.id()),
            ));
        }
        if self.by_url {
            match url::parse(&self.url) {
                Err(e) => out.push(problem(Field::Url, e)),
                Ok(parts) => {
                    if !self.driver.takes_scheme(&parts.scheme) {
                        out.push(problem(
                            Field::Url,
                            format!(
                                "the URL is `{}:`, the driver {}",
                                parts.scheme,
                                self.driver.name()
                            ),
                        ));
                    }
                }
            }
        } else if self.is_file() {
            if !self.memory && self.file.trim().is_empty() {
                out.push(problem(Field::File, "Choose a file or select In memory."));
            }
        } else if !self.port.trim().is_empty() && self.port.trim().parse::<u16>().is_err() {
            out.push(problem(Field::Port, "Enter a port between 0 and 65535."));
        }
        let seconds = self.auto_disconnect.trim();
        if !seconds.is_empty() && seconds.parse::<u32>().is_err() {
            out.push(problem(
                Field::AutoDisconnect,
                "Enter the idle timeout in whole seconds.",
            ));
        }
        if !self.is_file() {
            if self.ssl_cert.trim().is_empty() != self.ssl_key.trim().is_empty() {
                out.push(problem(
                    Field::SslCert,
                    "Provide both a client certificate and its key.",
                ));
            }
            if self.ssh {
                if self.ssh_host.trim().is_empty() {
                    out.push(problem(
                        Field::SshHost,
                        "Enter an SSH host or an alias from ~/.ssh/config.",
                    ));
                }
                let port =
                    |text: &str| text.trim().is_empty() || text.trim().parse::<u16>().is_ok();
                if !port(&self.ssh_port) {
                    out.push(problem(
                        Field::SshPort,
                        "Enter an SSH port between 0 and 65535.",
                    ));
                }
                if !port(&self.ssh_local_port) {
                    out.push(problem(
                        Field::SshLocalPort,
                        "Enter a local port between 0 and 65535.",
                    ));
                }
                if self.ssh_auth == SshAuth::Key && self.ssh_key.trim().is_empty() {
                    out.push(problem(Field::SshKey, "Select an SSH private key file."));
                }
            }
        }
        out
    }

    /// The row and the user's part `base` and `base_local` become: what the
    /// form shows is set, everything else kept. A relative file is read in
    /// `read_root` (where the form's text means it) and written relative to
    /// `write_root` where it is inside it.
    pub fn apply(
        &self,
        base: &Connection,
        base_local: &Local,
        read_root: &Path,
        write_root: &Path,
    ) -> Result<(Connection, Local), Vec<Problem>> {
        let problems = self.check();
        if !problems.is_empty() {
            return Err(problems);
        }
        let mut connection = base.clone();
        let mut local = base_local.clone();
        connection.name = self.name.trim().to_string();
        connection.driver = self.driver.clone();
        let keep = |text: &str| Some(text.trim().to_string()).filter(|text| !text.is_empty());
        if self.by_url {
            connection.url = keep(&self.url);
            connection.file = None;
            connection.host = None;
            connection.port = None;
            connection.database = None;
        } else {
            connection.url = None;
            if self.is_file() {
                connection.file = Some(if self.memory {
                    MEMORY.to_string()
                } else {
                    file_text(self.file.trim(), read_root, write_root)
                });
                connection.host = None;
                connection.port = None;
                connection.database = None;
            } else {
                connection.file = None;
                connection.host = keep(&self.host);
                connection.port = self.port.trim().parse().ok();
                connection.database = keep(&self.database);
            }
        }
        connection.options.read_only = self.read_only;
        connection.options.transactions = self.transactions;
        connection.options.auto_disconnect_seconds = self.auto_disconnect.trim().parse().ok();
        if self.is_file() {
            local.user = None;
        } else {
            local.user = keep(&self.user);
            local.auth = self.auth;
            local.save_password = self.save_password;
            let file = |text: &str| keep(text).map(|text| file_text(&text, read_root, write_root));
            let (ca, cert, key) = (
                file(&self.ssl_ca),
                file(&self.ssl_cert),
                file(&self.ssl_key),
            );
            let other_keys = base.ssl.as_ref().is_some_and(|ssl| !ssl.rest.is_empty());
            connection.ssl = if self.ssl_mode == SslMode::Prefer
                && ca.is_none()
                && cert.is_none()
                && key.is_none()
                && !other_keys
            {
                None
            } else {
                Some(Ssl {
                    mode: self.ssl_mode,
                    ca,
                    cert,
                    key,
                    ..base.ssl.clone().unwrap_or_default()
                })
            };
            connection.ssh = self.ssh.then(|| Ssh {
                host: self.ssh_host.trim().to_string(),
                port: self.ssh_port.trim().parse().ok(),
                user: keep(&self.ssh_user),
                auth: self.ssh_auth,
                key: match self.ssh_auth {
                    SshAuth::Key => file(&self.ssh_key),
                    _ => None,
                },
                local_port: self.ssh_local_port.trim().parse().ok(),
                ..base.ssh.clone().unwrap_or_default()
            });
        }
        Ok((connection.without_passwords(), local))
    }

    /// The file changed under an open form: every value the user left as
    /// it was loaded (`old`) takes the file's new one (`new`); what the
    /// user changed stays.
    pub fn rebase(&mut self, old: &Draft, new: &Draft) {
        macro_rules! follow {
            ($($field:ident),*) => {
                $(if self.$field == old.$field {
                    self.$field = new.$field.clone();
                })*
            };
        }
        follow!(
            name,
            driver,
            by_url,
            url,
            file,
            memory,
            host,
            port,
            database,
            user,
            auth,
            save_password,
            transactions,
            read_only,
            auto_disconnect,
            place,
            ssl_mode,
            ssl_ca,
            ssl_cert,
            ssl_key,
            ssh,
            ssh_host,
            ssh_port,
            ssh_user,
            ssh_auth,
            ssh_key,
            ssh_local_port
        );
    }
}

/// A file's path as the connection file keeps it: `~` as written, else
/// relative to `write_root` when inside it.
fn file_text(text: &str, read_root: &Path, write_root: &Path) -> String {
    if text.starts_with('~') {
        return text.to_string();
    }
    store_path(write_root, &resolve_path(read_root, text))
}

/// Percent-encodes what would end a URL's part early.
fn encode(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '/' | '?' | '#' | '@' | '%' | ' ' | ':' => {
                let mut bytes = [0u8; 4];
                for b in c.encode_utf8(&mut bytes).bytes() {
                    out.push_str(&format!("%{b:02X}"));
                }
            }
            c => out.push(c),
        }
    }
    out
}

/// Why a save wrote nothing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SaveError {
    /// The values: a line per field.
    Fields(Vec<Problem>),
    /// A file could not be read or written (it does not parse, say).
    File(String),
}

/// What a save wrote.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Saved {
    /// The connection's key now (a connection known by its name has a new
    /// one after a rename).
    pub key: String,
    pub name: String,
    /// The row was gone from its file and was added again.
    pub added_again: bool,
}

/// Adds `connection` keeping its id where it has one no other row has
/// (a move, an import); a new one otherwise. Its name is made unique.
/// Returns its key.
pub fn insert(connections: &mut Connections, mut connection: Connection, local: Local) -> String {
    let free = !connection.id.is_empty() && connections.get(&connection.id).is_none();
    if !free {
        return connections.add(connection, local, Path::new(""));
    }
    let base = connection.name.trim().to_string();
    connection.name = connections.unique_name(&base);
    let key = connection.id.clone();
    connections.shared.connections.push(connection);
    connections.set_local(&key, local);
    key
}

/// Writes `draft`: a new connection (`existing` none) into the pair
/// `to`, or the connection `existing.0` read from the pair `existing.1`.
/// A connection whose place changed leaves its old pair, with the user's
/// part, and keeps its id in the new one. `workspace` is where a new
/// connection's relative file is read.
pub fn save(
    draft: &Draft,
    existing: Option<(&str, &Files)>,
    to: &Files,
    workspace: &Path,
) -> Result<Saved, SaveError> {
    let mut target = Connections::load(to).map_err(SaveError::File)?;
    let fields = SaveError::Fields;
    let (key, added_again) = match existing {
        Some((key, from)) if from == to => match target.get(key).cloned() {
            Some(base) => {
                let local = target.local(key).cloned().unwrap_or_default();
                let (mut row, local) = draft
                    .apply(&base, &local, &to.root, &to.root)
                    .map_err(fields)?;
                let name = std::mem::replace(&mut row.name, base.name.clone());
                *target.get_mut(key).expect("found above") = row;
                target.set_local(key, local);
                // A connection known by its name is known by the new one.
                let at = index_of(&target, key);
                target.rename(key, &name);
                let key = at
                    .map(|at| target.shared.connections[at].key().to_string())
                    .unwrap_or_else(|| key.to_string());
                (key, false)
            }
            None => {
                let (row, local) = draft
                    .apply(
                        &Connection::default(),
                        &Local::default(),
                        &to.root,
                        &to.root,
                    )
                    .map_err(fields)?;
                (target.add(row, local, &to.root), true)
            }
        },
        Some((key, from)) => {
            let mut source = Connections::load(from).map_err(SaveError::File)?;
            let base = source.get(key).cloned();
            let local = source.local(key).cloned().unwrap_or_default();
            let gone = base.is_none();
            let mut base = base.unwrap_or_default();
            if base.id.is_empty() {
                // Its key was its name: a row of the other pair gets an id.
                base.id = crate::connections::new_id();
            }
            let (row, local) = draft
                .apply(&base, &local, &from.root, &to.root)
                .map_err(fields)?;
            let key_now = insert(&mut target, row, local);
            target.save(to).map_err(SaveError::File)?;
            source.remove(key);
            source.save(from).map_err(SaveError::File)?;
            let name = target
                .get(&key_now)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            return Ok(Saved {
                key: key_now,
                name,
                added_again: gone,
            });
        }
        None => {
            let (row, local) = draft
                .apply(
                    &Connection::default(),
                    &Local::default(),
                    workspace,
                    &to.root,
                )
                .map_err(fields)?;
            (target.add(row, local, &to.root), false)
        }
    };
    target.save(to).map_err(SaveError::File)?;
    let name = target.get(&key).map(|c| c.name.clone()).unwrap_or_default();
    Ok(Saved {
        key,
        name,
        added_again,
    })
}

/// Removes a connection from its pair; returns it (none: it was gone).
pub fn delete(files: &Files, key: &str) -> Result<Option<Connection>, String> {
    let mut connections = Connections::load(files)?;
    let gone = connections.remove(key);
    if gone.is_some() {
        connections.save(files)?;
    }
    Ok(gone)
}

/// Renames a connection in its pair. Returns its key after (a connection
/// known by its name is known by the new one), none where nothing changed.
pub fn rename(files: &Files, key: &str, name: &str) -> Result<Option<String>, String> {
    let mut connections = Connections::load(files)?;
    let Some(at) = index_of(&connections, key) else {
        return Ok(None);
    };
    if !connections.rename(key, name) {
        return Ok(None);
    }
    connections.save(files)?;
    Ok(Some(connections.shared.connections[at].key().to_string()))
}

fn index_of(connections: &Connections, key: &str) -> Option<usize> {
    connections
        .shared
        .connections
        .iter()
        .position(|c| c.key() == key)
}

/// What [`add_all`] did.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Added {
    /// The keys of the connections added, in order.
    pub keys: Vec<String>,
    /// The names of those already there (the same id), left as they were.
    pub already: Vec<String>,
}

/// Adds pasted or imported connections to a pair: a row whose id the pair
/// already has is left out (an import done twice adds nothing).
pub fn add_all(files: &Files, rows: Vec<(Connection, Local)>) -> Result<Added, String> {
    let mut connections = Connections::load(files)?;
    let mut added = Added::default();
    for (connection, local) in rows {
        if !connection.id.is_empty() && connections.get(&connection.id).is_some() {
            added.already.push(connection.name.clone());
            continue;
        }
        added.keys.push(insert(
            &mut connections,
            connection.without_passwords(),
            local,
        ));
    }
    if !added.keys.is_empty() {
        connections.save(files)?;
    }
    Ok(added)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::connections::{Options, SharedFile};

    #[test]
    fn every_driver_weep_has_is_a_row_of_the_form() {
        for driver in Driver::ALL {
            let row = row(&driver).unwrap_or_else(|| panic!("{} has no row", driver.id()));
            assert_eq!(row.shape == Shape::File, driver.is_file(), "{}", row.id);
            assert_eq!(row.port, driver.default_port(), "{}", row.id);
            assert_eq!(row.name, driver.name());
            assert_eq!(Driver::of_scheme(row.scheme), Some(driver.clone()));
        }
        // Each row once, and no row of a driver WEEP lacks.
        for (ix, r) in DRIVERS.iter().enumerate() {
            assert!(Driver::from(r.id.to_string()).is_supported(), "{}", r.id);
            assert!(!DRIVERS[..ix].iter().any(|o| o.id == r.id), "{}", r.id);
        }
        assert_eq!(row(&Driver::Other("oracle".into())), None);
    }

    #[test]
    fn the_url_follows_the_fields_and_the_fields_the_url() {
        let mut draft = Draft::new(Driver::Postgresql, Place::Workspace);
        draft.host = "db.internal".into();
        draft.port = "6543".into();
        draft.database = "shop floor".into();
        draft.fields_changed();
        assert_eq!(draft.url, "postgresql://db.internal:6543/shop%20floor");
        // Typed into the URL: the fields, the user and the password.
        let password = draft.set_url("jdbc:postgres://ann:s%40cret@[::1]:5433/app?sslmode=require");
        assert_eq!(password.as_deref(), Some("s@cret"));
        assert_eq!(
            draft.url,
            "jdbc:postgres://ann@[::1]:5433/app?sslmode=require"
        );
        assert_eq!(
            (
                draft.host.as_str(),
                draft.port.as_str(),
                draft.database.as_str()
            ),
            ("::1", "5433", "app")
        );
        assert_eq!(draft.user, "ann");
        // A field that agrees keeps the URL's parameters.
        draft.fields_changed();
        assert!(draft.url.ends_with("sslmode=require"));
        draft.port = "5434".into();
        draft.fields_changed();
        assert_eq!(draft.url, "postgresql://[::1]:5434/app");
        // A file URL picks the driver; memory is no file.
        draft.set_url("duckdb:data/lake.duckdb");
        assert_eq!(draft.driver, Driver::Duckdb);
        assert_eq!(
            (draft.file.as_str(), draft.memory),
            ("data/lake.duckdb", false)
        );
        draft.set_url("sqlite::memory:");
        assert_eq!((draft.driver.clone(), draft.memory), (Driver::Sqlite, true));
        assert_eq!(draft.url_text(), "sqlite::memory:");
        // What does not parse is kept as typed and moves nothing.
        draft.set_url("postgresql://host:port");
        assert_eq!(draft.driver, Driver::Sqlite);
        assert_eq!(draft.url, "postgresql://host:port");
    }

    #[test]
    fn switching_to_the_url_and_back_keeps_the_values() {
        let mut draft = Draft::new(Driver::Sqlite, Place::Workspace);
        draft.file = "data/shop.db".into();
        draft.set_by_url(true);
        assert_eq!(draft.url, "sqlite:data/shop.db");
        draft.set_url("sqlite:other.db");
        draft.set_by_url(false);
        assert_eq!(draft.file, "other.db");
        assert!(!draft.by_url);
    }

    #[test]
    fn what_is_wrong_is_said_per_field() {
        let mut draft = Draft::new(Driver::Sqlite, Place::Workspace);
        assert_eq!(draft.check()[0].field, Field::File);
        draft.memory = true;
        assert!(draft.check().is_empty());
        let mut server = Draft::new(Driver::Postgresql, Place::Workspace);
        server.port = "99999".into();
        server.auto_disconnect = "soon".into();
        let fields: Vec<Field> = server.check().iter().map(|p| p.field).collect();
        assert_eq!(fields, [Field::Port, Field::AutoDisconnect]);
        server.port.clear();
        server.auto_disconnect = "300".into();
        server.by_url = true;
        server.url = "duckdb:x".into();
        assert!(server.check()[0].text.contains("the driver PostgreSQL"));
        let other = Draft::new(Driver::Other("oracle".into()), Place::Workspace);
        assert!(other.check()[0].text.contains("oracle"));
    }

    #[test]
    fn a_save_changes_only_what_the_form_shows() {
        let file = SharedFile::parse(
            r#"{"connections": [{"id": "a1", "name": "app", "driver": "postgresql",
                "host": "db", "port": 6543, "database": "app",
                "options": {"keepAliveSeconds": 60, "transactions": "manual"},
                "ssl": {"mode": "verify-full"}, "properties": {"application_name": "W"},
                "color": "green", "team": "shop"}]}"#,
        )
        .unwrap();
        let base = &file.connections[0];
        let local = Local {
            user: Some("ann".into()),
            schemas: vec!["app:public".into()],
            ..Local::default()
        };
        let mut draft = Draft::of(base, Some(&local), Place::Workspace);
        assert_eq!(draft.transactions, Transactions::Manual);
        assert_eq!(draft.url, "postgresql://db:6543/app");
        draft.host = "db2".into();
        draft.save_password = SavePassword::Never;
        draft.auto_disconnect = "300".into();
        let root = Path::new("/w");
        let (row, local) = draft.apply(base, &local, root, root).unwrap();
        assert_eq!(row.host.as_deref(), Some("db2"));
        assert_eq!(row.options.keep_alive_seconds, Some(60));
        assert_eq!(row.options.auto_disconnect_seconds, Some(300));
        assert!(row.ssl.is_some() && row.properties.len() == 1);
        assert_eq!(row.color.as_deref(), Some("green"));
        assert!(row.rest.contains_key("team"));
        assert_eq!(local.schemas, ["app:public"]);
        assert_eq!(local.save_password, SavePassword::Never);
        assert_eq!(local.user.as_deref(), Some("ann"));
        // Nothing changed: the same row.
        let same = Draft::of(base, Some(&Local::default()), Place::Workspace);
        let (row, _) = same.apply(base, &Local::default(), root, root).unwrap();
        assert_eq!(&row, base);
    }

    #[test]
    fn the_encryption_and_the_tunnel_are_fields_and_a_urls_sslmode_one_of_them() {
        // A URL's `sslmode` and files become the fields, so they stay when
        // the fields are edited away from the URL.
        let mut draft = Draft::new(Driver::Postgresql, Place::Workspace);
        draft.set_url("postgresql://db.example/shop?sslmode=verify-full&sslrootcert=certs/ca.pem");
        assert_eq!(draft.ssl_mode, SslMode::VerifyFull);
        assert_eq!(draft.ssl_ca, "certs/ca.pem");
        draft.set_by_url(false);
        draft.host = "db2.example".into();
        draft.fields_changed();
        assert_eq!(draft.url, "postgresql://db2.example/shop");
        draft.ssh = true;
        draft.ssh_host = "bastion".into();
        draft.ssh_auth = SshAuth::Key;
        draft.ssh_key = "/w/keys/id".into();
        draft.ssh_local_port = "15432".into();
        let root = Path::new("/w");
        let none = Connection::default();
        let (row, _) = draft.apply(&none, &Local::default(), root, root).unwrap();
        let ssl = row.ssl.as_ref().unwrap();
        assert_eq!(ssl.mode, SslMode::VerifyFull);
        assert_eq!(ssl.ca.as_deref(), Some("certs/ca.pem"));
        let ssh = row.ssh.as_ref().unwrap();
        assert_eq!(ssh.host, "bastion");
        assert_eq!(ssh.key.as_deref(), Some("keys/id"));
        assert_eq!(ssh.local_port, Some(15432));
        // And back into the form as they were written.
        let again = Draft::of(&row, None, Place::Workspace);
        assert_eq!(
            (again.ssl_mode, again.ssh, again.ssh_key.as_str()),
            (SslMode::VerifyFull, true, "keys/id")
        );
        // `prefer` with no file is no `ssl`; no tunnel, no `ssh`.
        draft.ssl_mode = SslMode::Prefer;
        draft.ssl_ca.clear();
        draft.ssh = false;
        let (row, _) = draft.apply(&none, &Local::default(), root, root).unwrap();
        assert!(row.ssl.is_none() && row.ssh.is_none());
        // What is wrong with them is said per field.
        draft.ssl_cert = "c.pem".into();
        draft.ssh = true;
        draft.ssh_host.clear();
        draft.ssh_auth = SshAuth::Key;
        draft.ssh_key.clear();
        draft.ssh_port = "x".into();
        let fields: Vec<Field> = draft.check().into_iter().map(|p| p.field).collect();
        assert_eq!(
            fields,
            [
                Field::SslCert,
                Field::SshHost,
                Field::SshPort,
                Field::SshKey
            ]
        );
    }

    #[test]
    fn a_file_is_kept_relative_to_its_folder() {
        let mut draft = Draft::new(Driver::Duckdb, Place::Workspace);
        draft.file = "/work/shop/data/lake.duckdb".into();
        let root = Path::new("/work/shop");
        let none = Connection::default();
        let (row, _) = draft.apply(&none, &Local::default(), root, root).unwrap();
        assert_eq!(row.file.as_deref(), Some("data/lake.duckdb"));
        // Moved to WEEP's config folder: absolute.
        draft.file = "data/lake.duckdb".into();
        let config = Path::new("/home/ann/.config/weep");
        let (row, _) = draft.apply(&none, &Local::default(), root, config).unwrap();
        // Joined as the platform joins (`/work/shop\data/lake.duckdb` on
        // Windows).
        let joined = root.join("data/lake.duckdb");
        assert_eq!(row.file.as_deref(), joined.to_str());
        draft.file = "~/lake.duckdb".into();
        let (row, _) = draft.apply(&none, &Local::default(), root, root).unwrap();
        assert_eq!(row.file.as_deref(), Some("~/lake.duckdb"));
        draft.memory = true;
        let (row, local) = draft.apply(&none, &Local::default(), root, root).unwrap();
        assert_eq!(row.file.as_deref(), Some(MEMORY));
        assert_eq!(local, Local::default());
    }

    #[test]
    fn a_url_with_a_password_is_written_without_it() {
        let mut draft = Draft::new(Driver::Postgresql, Place::Workspace);
        draft.by_url = true;
        // As if typed past `set_url` (a hand edit's text).
        draft.url = "postgresql://ann:hunter2@db/app".into();
        let root = Path::new("/w");
        let (row, _) = draft
            .apply(&Connection::default(), &Local::default(), root, root)
            .unwrap();
        assert_eq!(row.url.as_deref(), Some("postgresql://ann@db/app"));
        assert_eq!(row.host, None);
    }

    #[test]
    fn a_hand_edit_reaches_what_the_user_left_alone() {
        let mut old = Draft::new(Driver::Postgresql, Place::Workspace);
        old.host = "db".into();
        old.database = "app".into();
        let mut shown = old.clone();
        shown.database = "mine".into();
        let mut new = old.clone();
        new.host = "db2".into();
        new.database = "theirs".into();
        new.read_only = true;
        shown.rebase(&old, &new);
        assert_eq!(shown.host, "db2");
        assert_eq!(shown.database, "mine");
        assert!(shown.read_only);
    }

    fn files(dir: &Path) -> (Files, Files) {
        let workspace = Files::workspace(&dir.join("w"));
        let user = Files::user(&dir.join("config"));
        (workspace, user)
    }

    #[test]
    fn a_new_connection_is_written_and_edited_in_its_file() {
        let dir = tempfile::tempdir().unwrap();
        let (workspace, _) = files(dir.path());
        let mut draft = Draft::new(Driver::Sqlite, Place::Workspace);
        draft.file = "shop.db".into();
        let saved = save(&draft, None, &workspace, &workspace.root).unwrap();
        assert_eq!(saved.name, "shop.db");
        let text = std::fs::read_to_string(&workspace.shared.write).unwrap();
        assert!(text.contains("\"file\": \"shop.db\""), "{text}");
        // Hand-written keys survive an edit through the form.
        let with_key = text.replace("\"driver\"", "\"team\": \"shop\",\n      \"driver\"");
        std::fs::write(&workspace.shared.write, with_key).unwrap();
        let loaded = Connections::load(&workspace).unwrap();
        let mut draft = Draft::of(loaded.get(&saved.key).unwrap(), None, Place::Workspace);
        draft.name = "shop".into();
        draft.read_only = true;
        let again = save(
            &draft,
            Some((&saved.key, &workspace)),
            &workspace,
            &workspace.root,
        )
        .unwrap();
        assert_eq!(again.key, saved.key);
        let loaded = Connections::load(&workspace).unwrap();
        let row = loaded.get(&saved.key).unwrap();
        assert_eq!(row.name, "shop");
        assert_eq!(
            row.options,
            Options {
                read_only: true,
                ..Options::default()
            }
        );
        assert!(row.rest.contains_key("team"));
        // Nothing to say: the per-user file is not made.
        assert!(!workspace.local.write.exists());
        // Its values wrong: nothing is written.
        draft.memory = false;
        draft.file.clear();
        let error = save(
            &draft,
            Some((&saved.key, &workspace)),
            &workspace,
            &workspace.root,
        );
        assert!(matches!(error, Err(SaveError::Fields(_))));
    }

    #[test]
    fn a_connection_moved_to_the_other_folder_keeps_its_id_and_its_part() {
        let dir = tempfile::tempdir().unwrap();
        let (workspace, user) = files(dir.path());
        let mut draft = Draft::new(Driver::Postgresql, Place::Workspace);
        draft.host = "db".into();
        draft.user = "ann".into();
        let saved = save(&draft, None, &workspace, &workspace.root).unwrap();
        draft.place = Place::User;
        let moved = save(
            &draft,
            Some((&saved.key, &workspace)),
            &user,
            &workspace.root,
        )
        .unwrap();
        assert_eq!(moved.key, saved.key);
        assert!(Connections::load(&workspace)
            .unwrap()
            .get(&saved.key)
            .is_none());
        let there = Connections::load(&user).unwrap();
        assert_eq!(
            there.local(&saved.key).unwrap().user.as_deref(),
            Some("ann")
        );
    }

    #[test]
    fn a_row_gone_from_its_file_is_added_again() {
        let dir = tempfile::tempdir().unwrap();
        let (workspace, _) = files(dir.path());
        let mut draft = Draft::new(Driver::Sqlite, Place::Workspace);
        draft.memory = true;
        let saved = save(
            &draft,
            Some(("gone", &workspace)),
            &workspace,
            &workspace.root,
        )
        .unwrap();
        assert!(saved.added_again);
        assert_ne!(saved.key, "gone");
    }

    #[test]
    fn delete_and_rename_edit_the_file() {
        let dir = tempfile::tempdir().unwrap();
        let (workspace, _) = files(dir.path());
        std::fs::create_dir_all(workspace.shared.write.parent().unwrap()).unwrap();
        std::fs::write(
            &workspace.shared.write,
            r#"{"connections": [{"name": "app", "driver": "sqlite", "file": "a.db"},
                {"id": "x", "name": "b", "driver": "sqlite", "file": "b.db"}]}"#,
        )
        .unwrap();
        std::fs::write(
            &workspace.local.write,
            r#"{"connections": {"app": {"user": "ann"}}}"#,
        )
        .unwrap();
        // Known by its name: the key follows it, the user's part too.
        let key = rename(&workspace, "app", "app (old)").unwrap();
        assert_eq!(key.as_deref(), Some("app (old)"));
        let loaded = Connections::load(&workspace).unwrap();
        assert_eq!(
            loaded.local("app (old)").unwrap().user.as_deref(),
            Some("ann")
        );
        assert_eq!(rename(&workspace, "x", "b").unwrap(), None);
        assert_eq!(rename(&workspace, "x", "c").unwrap().as_deref(), Some("x"));
        let gone = delete(&workspace, "x").unwrap();
        assert_eq!(gone.unwrap().name, "c");
        assert_eq!(delete(&workspace, "x").unwrap(), None);
        assert_eq!(
            Connections::load(&workspace)
                .unwrap()
                .shared
                .connections
                .len(),
            1
        );
    }

    #[test]
    fn what_is_added_twice_is_there_once() {
        let dir = tempfile::tempdir().unwrap();
        let (workspace, _) = files(dir.path());
        let row = Connection {
            id: "0a1b".into(),
            name: "shop".into(),
            driver: Driver::Sqlite,
            file: Some("shop.db".into()),
            ..Connection::default()
        };
        let plain = Connection {
            id: String::new(),
            ..row.clone()
        };
        let rows = vec![(row.clone(), Local::default()), (plain, Local::default())];
        let added = add_all(&workspace, rows).unwrap();
        assert_eq!(added.keys[0], "0a1b");
        let names: Vec<String> = Connections::load(&workspace)
            .unwrap()
            .shared
            .connections
            .iter()
            .map(|c| c.name.clone())
            .collect();
        assert_eq!(names, ["shop", "shop 2"]);
        let again = add_all(&workspace, vec![(row, Local::default())]).unwrap();
        assert_eq!(
            (again.keys.len(), again.already.clone()),
            (0, vec!["shop".to_string()])
        );
    }
}
