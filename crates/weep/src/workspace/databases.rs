//! The databases pack's side of the workspace, step 4 (`docs/roadmap.md`):
//! the store of connections (`database_store.rs`, whose top comment is its
//! API for the console and the grid), the Database tool over it
//! (`database_tool.rs`) and the `weep/database/*` actions.
//!
//! - **Quiet until needed** (rule 4 of admission, [`shows`], tested): the
//!   tool is offered (the `+` chooser, Goto's Tools) and its actions are
//!   listed in Goto only in a workspace that holds a `.sql` file, a
//!   database file (`.sqlite`, `.sqlite3`, `.db`, `.duckdb`) or the
//!   connections file `.weep/connections.json` (or Fleet's folder's
//!   `.fleet/weep.connections.json`, read while `.weep` has none). Looked
//!   at with the file index and when the connection files change.
//! - **No connection unasked**: the store opens one on Connect, Refresh,
//!   Test Connection or a statement, never by itself.
//! - **The password** is asked in Fleet's confirm dialog with a field
//!   (the form of "Push to a New Remote Branch"), the field painted as
//!   bullets, with a check box only where the password can be kept
//!   (`weep_db::secrets` decides, the store carries it out).
//! - **`weep/database/open-connections`** opens the connections file in the
//!   editor: the workspace's, or WEEP's own where the selected connection is
//!   from there. The workspace's is always `.weep`'s, the one WEEP writes:
//!   where only Fleet's folder has one, it is copied to `.weep` first, so
//!   Fleet's is never edited in place. A workspace without one gets it
//!   written on this action alone ([`skeleton`], tested): a row for each database file found in
//!   the workspace, or one SQLite database in memory as the example (a row
//!   naming a file that is not there would make SQLite create it), with the
//!   format said in the first row's `comment` (the file is JSON and takes
//!   no comment of its own).
//! - **Test Connection** answers in a notification: the database, its
//!   version and the time of one small query, or the database's error.
//! - **DuckDB's library** (`weep_db::library`) is not in WEEP's binary: a
//!   connect that finds none on the machine is answered with what was
//!   looked for and where, and a notification whose link installs DuckDB's
//!   pinned release into WEEP's own `libraries` folder, on that click only
//!   (rule 4 of admission, as a debug adapter's); then the user connects
//!   again. The words are estimates.
//!
//! [`DatabaseToolEvent::OpenTable`] (a double click or Enter on a table)
//! shows the table's rows through the console (`workspace/console.rs`),
//! and [`DatabaseToolEvent::Disconnect`] goes through its question about
//! an open transaction.

use super::*;
use crate::database_store::{ConnectionId, DatabaseStore, DdlEvent, Scope, StoreEvent};
use crate::database_tool::{DatabaseTool, DatabaseToolEvent, Verb};
use crate::dialog::DialogEvent;
use weep_db::secrets::Keep;
use weep_db::{Connection, Connections, Driver, Files, Local};

/// The field's label for what `ssh` asked (`SSH asks: Enter passphrase for
/// key '...'`): the key's passphrase, else a password.
pub fn ssh_secret_label(asked: &str) -> &'static str {
    if asked.to_lowercase().contains("passphrase") {
        "SSH key passphrase"
    } else {
        "SSH password"
    }
}

/// The notification's title when DuckDB's library is missing.
const DUCKDB_MISSING: &str = "DuckDB is not installed";

/// The link's words (a language server's and a debug adapter's).
const DUCKDB_INSTALL_LINK: &str = "Install into WEEP's folder";

/// What an install under way says.
fn duckdb_installing() -> String {
    format!("Installing DuckDB {}...", weep_db::library::VERSION)
}

/// Who waits for the answer to a connect's question (a password, the SSH
/// tunnel's secret, an unknown SSH host): a connect of the store's, or the
/// connection form's Test Connection. Both are asked through the same
/// dialogs ([`Workspace::ask_database_password`],
/// [`Workspace::ask_ssh_host`]).
#[derive(Clone)]
pub(super) enum Asker {
    Store(ConnectionId),
    Form(gpui::WeakEntity<crate::connection_form::ConnectionForm>),
}

/// The store, the tool's view and whether the workspace shows them.
pub(super) struct DatabasesState {
    pub(super) store: Entity<DatabaseStore>,
    pub(super) tool: Entity<DatabaseTool>,
    /// Rule 4: the workspace holds something of a database.
    pub(super) shown: bool,
    /// The workspace holds a file that shows as a table (CSV, TSV).
    tables: bool,
    /// What the files of the last index hold, read off the main thread
    /// with the walk ([`DatabaseFiles::among`]).
    pub(super) files: DatabaseFiles,
    /// The password dialog that is up, and whose it is.
    asking: Option<(Asker, Entity<ConfirmDialog>)>,
    /// DuckDB's library is being installed from the notification's link.
    installing: bool,
}

/// What a workspace's files hold for the database tools: a SQL or
/// database file (rule 4), a file that shows as a table.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub(super) struct DatabaseFiles {
    database: bool,
    tables: bool,
}

impl DatabaseFiles {
    /// Among the files of the root folder itself and the index's `entries`
    /// (a pass over every file: the walk's thread runs it).
    pub(super) fn among(root: &Path, entries: &[String]) -> DatabaseFiles {
        let top = top_files(root);
        let names = top.iter().chain(entries).map(String::as_str);
        DatabaseFiles {
            // A database file git ignores (Rails' `db/development.sqlite3`,
            // a `data/app.db`) counts too, found by a short walk that only
            // runs where the index shows nothing of a database.
            database: shows(names.clone(), false) || ignored_database_file(root),
            tables: has_table_file(names),
        }
    }
}

impl DatabasesState {
    pub(super) fn new(root: PathBuf, cx: &mut App) -> DatabasesState {
        let store = cx.new(|cx| DatabaseStore::new(root.clone(), cx));
        let tool = cx.new(|cx| {
            let mut tool = DatabaseTool::new(store.clone(), cx);
            tool.remember_in(root.clone(), cx);
            tool
        });
        DatabasesState {
            store,
            tool,
            shown: false,
            tables: false,
            files: DatabaseFiles::default(),
            asking: None,
            installing: false,
        }
    }
}

pub(super) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::database_jump_to_tool))
        .on_action(cx.listener(Workspace::database_connect))
        .on_action(cx.listener(Workspace::database_disconnect))
        .on_action(cx.listener(Workspace::database_refresh))
        .on_action(cx.listener(Workspace::database_cancel))
        .on_action(cx.listener(Workspace::database_test_connection))
        .on_action(cx.listener(Workspace::database_copy_name))
        .on_action(cx.listener(Workspace::database_copy_qualified_name))
        .on_action(cx.listener(Workspace::database_open_connections))
        .on_action(cx.listener(Workspace::database_open_ddl))
        .on_action(cx.listener(Workspace::database_reveal))
        .on_action(cx.listener(Workspace::database_import_data))
}

/// The starts of the pack's action ids, for Goto to leave them out of a
/// workspace that has nothing for them: the database tools', a CSV file's
/// table's, the data grid's.
pub(super) const ACTIONS: &str = "weep/database/";
pub(super) const TABLE_ACTIONS: &str = "weep/csv/";
pub(super) const GRID_ACTIONS: &str = "weep/grid/";

/// Rule 4 for Goto's Actions: the starts of the ids left out. `databases`:
/// the workspace shows the database tools ([`shows`]); `tables`: it holds a
/// CSV or TSV file ([`has_table_file`]). A data grid is a statement's
/// result or such a file's table, so its actions wait for either.
pub fn hidden(databases: bool, tables: bool) -> Vec<&'static str> {
    let mut hidden = Vec::new();
    if !databases {
        hidden.push(ACTIONS);
    }
    if !tables {
        hidden.push(TABLE_ACTIONS);
    }
    if !databases && !tables {
        hidden.push(GRID_ACTIONS);
    }
    hidden
}

/// Whether one of these files can show as a table (`workspace/tables.rs`).
pub fn has_table_file<'a>(files: impl IntoIterator<Item = &'a str>) -> bool {
    files
        .into_iter()
        .any(|name| weep_db::datafile::Format::of(Path::new(name)).is_some())
}

/// The driver of a database file, by its name: `.sqlite`, `.sqlite3` and
/// `.db` are SQLite's, `.duckdb` DuckDB's.
pub fn database_file(name: &str) -> Option<Driver> {
    let extension = Path::new(name).extension()?.to_str()?;
    match extension.to_ascii_lowercase().as_str() {
        "sqlite" | "sqlite3" | "db" => Some(Driver::Sqlite),
        "duckdb" => Some(Driver::Duckdb),
        _ => None,
    }
}

fn is_sql(name: &str) -> bool {
    Path::new(name)
        .extension()
        .is_some_and(|extension| extension.eq_ignore_ascii_case("sql"))
}

/// Rule 4 for the database tools: whether a workspace with these files
/// shows them. `connections_file`: it has a connections file
/// (`.weep/connections.json` or Fleet's folder's).
pub fn shows<'a>(files: impl IntoIterator<Item = &'a str>, connections_file: bool) -> bool {
    connections_file
        || files
            .into_iter()
            .any(|name| is_sql(name) || database_file(name).is_some())
}

/// The most database files a new connections file gets rows for.
const SKELETON_ROWS: usize = 8;

/// What the first row's `comment` says in a file WEEP writes.
const SKELETON_COMMENT: &str = "`driver` is sqlite, duckdb, postgresql, mysql.8 or mariadb. A file database has `file` (a path, relative to the workspace, or :memory:), a server `host`, `port` and `database`; either may be one `url` instead. No password goes in this file: WEEP asks for it and keeps it in the system's keyring.";

/// The text of a new connections file for a workspace with these files
/// (paths relative to `root`): a connection per database file among them,
/// or one SQLite database in memory where there is none.
pub fn skeleton<'a>(root: &Path, files: impl IntoIterator<Item = &'a str>) -> String {
    let mut connections = Connections::default();
    let mut found: Vec<(&str, Driver)> = files
        .into_iter()
        .filter_map(|name| Some((name, database_file(name)?)))
        .collect();
    found.sort_by_key(|(name, _)| *name);
    found.dedup_by_key(|(name, _)| *name);
    found.truncate(SKELETON_ROWS);
    for (file, driver) in found {
        let connection = Connection {
            driver,
            file: Some(file.to_string()),
            ..Connection::default()
        };
        connections.add(connection, Local::default(), root);
    }
    if connections.shared.connections.is_empty() {
        let connection = Connection {
            name: "example".to_string(),
            driver: Driver::Sqlite,
            file: Some(weep_db::connections::MEMORY.to_string()),
            ..Connection::default()
        };
        connections.add(connection, Local::default(), root);
    }
    connections.shared.connections[0].comment = Some(SKELETON_COMMENT.to_string());
    connections.shared.to_text()
}

/// The names of the files in `root` itself, which are known before the
/// index is built (and whatever it leaves out, as an ignored `.db`).
fn top_files(root: &Path) -> Vec<String> {
    std::fs::read_dir(root)
        .into_iter()
        .flatten()
        .flatten()
        .filter(|e| e.file_type().is_ok_and(|t| !t.is_dir()))
        .filter_map(|e| e.file_name().into_string().ok())
        .collect()
}

/// How deep the walk for an ignored database file goes below the root
/// (`db/development.sqlite3` is at 2), and the most entries it reads
/// (estimates, `docs/databases.md`, step 17).
const IGNORED_DEPTH: usize = 3;
const IGNORED_ENTRIES: usize = 2_000;

/// Folders the walk for an ignored database file never enters: what
/// package managers and builds fill, and the version control's own.
const IGNORED_SKIPS: &[&str] = &[
    ".git",
    ".hg",
    ".svn",
    "node_modules",
    "target",
    ".venv",
    "venv",
    "__pycache__",
    "vendor",
    "build",
    "dist",
    "bin",
    "obj",
    ".gradle",
    ".idea",
    ".vs",
];

/// Whether a database file lies in `root`'s first [`IGNORED_DEPTH`] levels
/// of folders, `.gitignore` or not (the file index leaves ignored files
/// out, and databases are commonly ignored): breadth first, at most
/// [`IGNORED_ENTRIES`] entries read, never into [`IGNORED_SKIPS`], a folder
/// with a `CACHEDIR.TAG` or a link. Reads names only, opens no file.
pub fn ignored_database_file(root: &Path) -> bool {
    let mut queue = std::collections::VecDeque::from([(root.to_path_buf(), 0usize)]);
    let mut read = 0usize;
    while let Some((dir, depth)) = queue.pop_front() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for entry in entries.flatten() {
            read += 1;
            if read > IGNORED_ENTRIES {
                return false;
            }
            let Ok(kind) = entry.file_type() else {
                continue;
            };
            let name = entry.file_name();
            let Some(name) = name.to_str() else { continue };
            if kind.is_file() {
                if database_file(name).is_some() {
                    return true;
                }
            } else if kind.is_dir()
                && depth + 1 < IGNORED_DEPTH
                && !IGNORED_SKIPS.contains(&name)
                && !entry.path().join("CACHEDIR.TAG").exists()
            {
                queue.push_back((entry.path(), depth + 1));
            }
        }
    }
    false
}

/// Test Connection's notification: its title and text.
pub fn tested_words(
    name: &str,
    result: &Result<(weep_db::ServerInfo, Duration), String>,
) -> (String, String) {
    match result {
        Ok((server, took)) => {
            let mut what = format!("{} {}", server.product, server.version)
                .trim()
                .to_string();
            if let Some(link) = server.link() {
                what = format!("{what} ({link})");
            }
            (
                format!("Connected to {name}"),
                format!("{what}, answered in {:.1} ms", took.as_secs_f64() * 1000.),
            )
        }
        Err(error) => (format!("Cannot connect to {name}"), error.clone()),
    }
}

/// The password dialog's check box: where the password would be kept.
pub fn keep_label(keep: Keep) -> Option<&'static str> {
    match keep {
        Keep::Keyring => Some("Save in the system's keyring"),
        Keep::Memory => Some("Remember until WEEP quits"),
        Keep::Nowhere => None,
    }
}

impl Workspace {
    /// The workspace's database connections: what the console and the grid
    /// stand on (`database_store.rs`).
    #[allow(dead_code)]
    pub(crate) fn database_store(&self) -> &Entity<DatabaseStore> {
        &self.databases.store
    }

    pub(super) fn init_databases(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let store = self.databases.store.clone();
        cx.subscribe(&store, |this, _, event: &StoreEvent, cx| {
            this.on_database_store_event(event, cx)
        })
        .detach();
        cx.subscribe(&store, |this, _, event: &DdlEvent, cx| {
            this.show_ddl(event, cx)
        })
        .detach();
        let tool = self.databases.tool.clone();
        cx.subscribe_in(&tool, window, Self::on_debug_view_event)
            .detach();
        cx.subscribe_in(
            &tool,
            window,
            |this, _, event: &DatabaseToolEvent, window, cx| {
                this.on_database_tool_event(event, window, cx)
            },
        )
        .detach();
        // A password dialog that another dialog took the place of was
        // closed without an answer.
        cx.observe_self(|this, cx| this.database_dialog_gone(cx))
            .detach();
        self.databases.files = DatabaseFiles::among(&self.root, self.file_index.entries());
        self.databases_indexed(cx);
    }

    /// The password dialog is no longer the one shown, and nobody answered
    /// it: nothing connects.
    fn database_dialog_gone(&mut self, cx: &mut Context<Self>) {
        let gone = match &self.databases.asking {
            Some((_, asked)) => self.dialog.as_ref() != Some(asked),
            None => false,
        };
        if gone {
            if let Some((asker, _)) = self.databases.asking.take() {
                self.asking_cancelled(asker, cx);
            }
        }
    }

    /// Looks again at whether the workspace shows the database tools: with
    /// a new file index, and when the connection files change.
    pub(super) fn databases_indexed(&mut self, cx: &mut Context<Self>) {
        let files = self.databases.files;
        let shown = files.database || self.databases.store.read(cx).has_workspace_file();
        let tables = files.tables;
        if shown != self.databases.shown || tables != self.databases.tables {
            self.databases.shown = shown;
            self.databases.tables = tables;
            cx.notify();
        }
    }

    /// Whether the Database tool is offered here (rule 4).
    pub(super) fn offers_databases(&self) -> bool {
        self.databases.shown
    }

    /// The actions Goto leaves out of this workspace.
    pub(super) fn hidden_actions(&self) -> Vec<&'static str> {
        let mut hidden = hidden(self.databases.shown, self.databases.tables);
        // M12: the actions of a tool on a rung no language present has.
        hidden.extend(self.present.hidden_actions());
        // A language's own actions where no file of it is (a Markdown table's).
        hidden.extend(self.present.hidden_language_actions());
        hidden
    }

    fn on_database_store_event(&mut self, event: &StoreEvent, cx: &mut Context<Self>) {
        match event {
            StoreEvent::Connections => self.databases_indexed(cx),
            StoreEvent::Password {
                connection,
                name,
                user,
                keep,
                refused,
                ssh,
            } => self.ask_database_password(
                Asker::Store(connection.clone()),
                name,
                user.as_deref(),
                *keep,
                refused.clone(),
                *ssh,
                cx,
            ),
            StoreEvent::HostKey {
                connection,
                name,
                message,
            } => self.ask_ssh_host(Asker::Store(connection.clone()), name, message, cx),
            StoreEvent::Tested { name, result, .. } => {
                let (title, text) = tested_words(name, result);
                let level = if result.is_ok() {
                    Level::Info
                } else {
                    Level::Error
                };
                self.notify(level, title, Some(text), cx);
            }
            StoreEvent::Missing(_) => self.offer_duckdb(cx),
            // The console's (`workspace/console.rs`).
            _ => {}
        }
    }

    /// DuckDB's library is not on this machine: the connect's error says
    /// where it was looked for; this says it can be installed, with the
    /// link that does it where DuckDB publishes one for this system.
    fn offer_duckdb(&mut self, cx: &mut Context<Self>) {
        if self.databases.installing {
            self.notify(Level::Info, duckdb_installing(), None, cx);
            return;
        }
        let own = crate::database_store::libraries_dir();
        let Some(own) = own.filter(|_| weep_db::library::release().is_some()) else {
            let text = "DuckDB publishes no library for this system: install DuckDB 2.x where \
                        the system's loader finds it";
            self.notify_error(DUCKDB_MISSING, text.to_string(), cx);
            return;
        };
        let weak = cx.weak_entity();
        let install: crate::notifications::LinkFn = Rc::new(move |_, cx| {
            let _ = weak.update(cx, |this, cx| this.install_duckdb(own.clone(), cx));
        });
        let text = format!(
            "WEEP can download DuckDB {} (some {} MB) into its own folder",
            weep_db::library::VERSION,
            weep_db::library::release().map_or(0, |r| r.size.div_ceil(1_000_000)),
        );
        self.notifications.update(cx, |n, cx| {
            let link = (DUCKDB_INSTALL_LINK.into(), install);
            n.push_linked(Level::Error, DUCKDB_MISSING, Some(text), link, cx)
        });
    }

    /// The link's click: DuckDB's release downloaded, checked and unpacked
    /// into WEEP's folder off the main thread; the next connect loads it.
    fn install_duckdb(&mut self, own: PathBuf, cx: &mut Context<Self>) {
        if self.databases.installing {
            return;
        }
        self.databases.installing = true;
        self.notify(Level::Info, duckdb_installing(), None, cx);
        cx.spawn(async move |this, cx| {
            let done = cx
                .background_spawn(async move { weep_db::library::install(&own) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.databases.installing = false;
                let name = format!("DuckDB {}", weep_db::library::VERSION);
                match done {
                    Ok(_) => this.notify(
                        Level::Success,
                        format!("Installed {name}"),
                        Some("Connect again to use it".into()),
                        cx,
                    ),
                    Err(e) => this.notify_error(&format!("{name} was not installed"), e, cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn on_database_tool_event(
        &mut self,
        event: &DatabaseToolEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            DatabaseToolEvent::Disconnect(id) => self.disconnect_asking(id, cx),
            DatabaseToolEvent::OpenDdl { connection, object } => {
                self.databases
                    .store
                    .update(cx, |store, cx| store.ddl(connection, object.clone(), cx));
            }
            // Its rows in a result tab (`workspace/console.rs`).
            DatabaseToolEvent::OpenTable {
                connection,
                schema,
                table,
            } => self.open_table(connection, schema, table, cx),
            // The revisit's step 12 (`workspace/connection_forms.rs`).
            DatabaseToolEvent::NewConnection(driver) => {
                self.open_connection_form(None, driver.clone(), window, cx)
            }
            DatabaseToolEvent::Edit(id) => {
                self.open_connection_form(Some(id.clone()), None, window, cx)
            }
            DatabaseToolEvent::Rename(id) => self.ask_rename_connection(id.clone(), cx),
            DatabaseToolEvent::Delete(id) => self.ask_delete_connection(id.clone(), cx),
            DatabaseToolEvent::Paste(scope) => self.paste_connections(*scope, cx),
            DatabaseToolEvent::Import => self.import_datagrip(cx),
            // Revisit step 13: the file is asked for (`workspace/tables.rs`).
            DatabaseToolEvent::ImportData {
                connection,
                schema,
                table,
            } => self.ask_import_file(connection.clone(), schema.clone(), table.clone(), cx),
        }
    }

    /// Fleet's confirm dialog with a field: the password of a connection.
    /// Enter or "Connect" hands it to the store; Escape, the cross or
    /// "Cancel" tells the store nothing connects.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn ask_database_password(
        &mut self,
        id: Asker,
        name: &str,
        user: Option<&str>,
        keep: Keep,
        refused: Option<String>,
        ssh: bool,
        cx: &mut Context<Self>,
    ) {
        let label: SharedString = match user {
            // The SSH tunnel's: what `ssh` asked is the dialog's text.
            _ if ssh => ssh_secret_label(refused.as_deref().unwrap_or_default()).into(),
            Some(user) if !user.is_empty() => format!("Password of {user}").into(),
            _ => "Password".into(),
        };
        self.confirm(
            format!("Connect to {name}"),
            refused.map(Into::into),
            vec![
                DialogButton::primary("Connect"),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            |_, _, _| {},
        );
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        dialog.update(cx, |d, cx| {
            d.set_field(label, "", cx);
            d.mask_field(cx);
            if let Some(label) = keep_label(keep) {
                d.set_ticked_check(label, cx);
            }
        });
        if let Some(handle) = dialog.read(cx).field_focus(cx) {
            self.focus_later(handle, cx);
        }
        // The answer, whichever way the dialog closes.
        cx.subscribe(&dialog, |this, dialog, event: &DialogEvent, cx| {
            let Some((id, asked)) = this.databases.asking.take() else {
                return;
            };
            if asked != dialog {
                this.databases.asking = Some((id, asked));
                return;
            }
            let d = dialog.read(cx);
            if d.cancels(event) {
                this.asking_cancelled(id, cx);
            } else {
                let (password, keep) = (d.field_text(cx), d.checked());
                match id {
                    Asker::Store(id) => this.databases.store.update(cx, |store, cx| {
                        store.password_entered(&id, password, keep, cx)
                    }),
                    Asker::Form(form) => {
                        let _ = form.update(cx, |form, cx| form.secret_entered(password, keep, cx));
                    }
                }
            }
        })
        .detach();
        // A dialog this one replaced was another connection's question.
        if let Some((other, _)) = self.databases.asking.replace((id, dialog)) {
            self.asking_cancelled(other, cx);
        }
    }

    /// A question closed without an answer: nothing connects, nothing is
    /// tested.
    fn asking_cancelled(&mut self, asker: Asker, cx: &mut Context<Self>) {
        match asker {
            Asker::Store(id) => self
                .databases
                .store
                .update(cx, |store, cx| store.password_cancelled(&id, cx)),
            Asker::Form(form) => {
                let _ = form.update(cx, |form, cx| form.asking_cancelled(cx));
            }
        }
    }

    /// The SSH host is not in the user's known hosts: trust its key (the
    /// fingerprint is in `message`) and connect, or nothing connects.
    pub(super) fn ask_ssh_host(
        &mut self,
        id: Asker,
        name: &str,
        message: &str,
        cx: &mut Context<Self>,
    ) {
        self.confirm(
            format!("Connect to {name} through SSH?"),
            Some(format!("{message}. Trust it only where that is the host's own key.").into()),
            vec![
                DialogButton::primary("Trust and Connect"),
                DialogButton::secondary("Cancel"),
            ],
            cx,
            |_, _, _| {},
        );
        let Some(dialog) = self.dialog.clone() else {
            return;
        };
        cx.subscribe(&dialog, |this, dialog, event: &DialogEvent, cx| {
            let Some((id, asked)) = this.databases.asking.take() else {
                return;
            };
            if asked != dialog {
                this.databases.asking = Some((id, asked));
                return;
            }
            let trust = !dialog.read(cx).cancels(event);
            match id {
                Asker::Store(id) => this
                    .databases
                    .store
                    .update(cx, |store, cx| store.host_answered(&id, trust, cx)),
                Asker::Form(form) => {
                    let _ = form.update(cx, |form, cx| form.host_answered(trust, cx));
                }
            }
        })
        .detach();
        if let Some((other, _)) = self.databases.asking.replace((id, dialog)) {
            self.asking_cancelled(other, cx);
        }
    }

    pub(super) fn database_verb(
        &mut self,
        verb: Verb,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.jump_to_tool(Tool::Database, window, cx);
        self.databases.tool.update(cx, |tool, cx| {
            tool.act(verb, cx);
        });
    }

    /// `weep/database/jump-to-tool`.
    fn database_jump_to_tool(
        &mut self,
        _: &DatabaseJumpToTool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.jump_to_tool(Tool::Database, window, cx);
    }

    /// `weep/database/connect`: opens the selected row's connection.
    fn database_connect(
        &mut self,
        _: &DatabaseConnect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Connect, window, cx);
    }

    /// `weep/database/disconnect`.
    fn database_disconnect(
        &mut self,
        _: &DatabaseDisconnect,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Disconnect, window, cx);
    }

    /// `weep/database/refresh`: reads the catalog again, the selected
    /// row's schema or the whole connection.
    fn database_refresh(
        &mut self,
        _: &DatabaseRefresh,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Refresh, window, cx);
    }

    /// `weep/database/cancel`: stops what the connection is running.
    fn database_cancel(&mut self, _: &DatabaseCancel, window: &mut Window, cx: &mut Context<Self>) {
        // A console with something running stops that.
        if self.cancel_console(cx) {
            return;
        }
        self.database_verb(Verb::Cancel, window, cx);
    }

    /// `weep/database/test-connection`.
    fn database_test_connection(
        &mut self,
        _: &DatabaseTestConnection,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::Test, window, cx);
    }

    /// `weep/database/copy-name`: the selected row's name to the clipboard.
    fn database_copy_name(
        &mut self,
        _: &DatabaseCopyName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::CopyName, window, cx);
    }

    /// `weep/database/copy-qualified-name`: the selected row's name as a
    /// statement writes it, quoted, with its schema.
    fn database_copy_qualified_name(
        &mut self,
        _: &DatabaseCopyQualifiedName,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::CopyQualifiedName, window, cx);
    }

    /// `weep/database/open-ddl`: the selected object's definition, read
    /// from the database and shown read-only ([`Workspace::show_ddl`]).
    fn database_open_ddl(
        &mut self,
        _: &DatabaseOpenDdl,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::OpenDdl, window, cx);
    }

    /// A definition read (Open DDL): written read-only beside the
    /// connection's catalog cache, attached to the connection and opened,
    /// or the database's words in a notification.
    fn show_ddl(&mut self, event: &DdlEvent, cx: &mut Context<Self>) {
        let title = format!("Cannot show the definition of {}", event.object.name);
        let text = match &event.result {
            Ok(text) => text,
            Err(e) => {
                self.notify_error(&title, e.to_string(), cx);
                return;
            }
        };
        let path = self
            .databases
            .store
            .read(cx)
            .ddl_path(&event.connection, &event.object);
        let Some(path) = path else {
            self.notify_error(
                &title,
                "WEEP has no config folder to write it in".into(),
                cx,
            );
            return;
        };
        if let Err(e) = weep_db::ddl::write_read_only(&path, text) {
            self.notify_error(&title, format!("{}: {e}", path.display()), cx);
            return;
        }
        // Its own connection, for completion and Reveal.
        self.attach_sql_file(path.clone(), event.connection.clone(), cx);
        let open = self
            .documents
            .iter()
            .find(|d| d.read(cx).path.as_deref() == Some(path.as_path()))
            .cloned();
        if let Some(doc) = open {
            doc.update(cx, |doc, cx| {
                let _ = doc.reload_from_disk(cx);
                doc.check_file(cx);
            });
        }
        self.open_path(path, false, cx);
        self.focus_active_editor(cx);
    }

    /// `weep/database/reveal`: the object named at the active SQL file's
    /// caret selected in the Database tool, every row above it unfolded.
    /// It reads only the catalog the store has (the last read, or the
    /// cache's): nothing connects.
    fn database_reveal(&mut self, _: &DatabaseReveal, window: &mut Window, cx: &mut Context<Self>) {
        let Some((editor, path)) = self.console_file(cx) else {
            self.notify(
                Level::Info,
                "No SQL file",
                Some(
                    "Put the caret on a name in a .sql file to find it in the Database tool".into(),
                ),
                cx,
            );
            return;
        };
        let Some(info) = self.console_connection(&path, cx) else {
            self.notify(
                Level::Info,
                "No connection",
                Some("Choose the connection this file runs on first".into()),
                cx,
            );
            return;
        };
        let (text, caret) =
            editor.update(cx, |e, cx| (e.document.read(cx).buffer.text(), e.caret(cx)));
        let catalog = info.catalog.clone();
        let cx_complete = weep_db::complete::Context {
            driver: &info.driver,
            catalog: catalog.as_deref(),
        };
        let found = match weep_db::reveal::named_at(&text, caret, cx_complete) {
            None => Err("There is no name at the caret".to_string()),
            Some(Err(words)) => Err(words),
            Some(Ok(named)) => catalog
                .as_deref()
                .and_then(|c| crate::database_tool::node_of(&info.id, c, &named))
                .ok_or_else(|| "The Database tool has no row for it".to_string()),
        };
        match found {
            Ok(node) => {
                self.jump_to_tool(Tool::Database, window, cx);
                self.databases
                    .tool
                    .update(cx, |tool, cx| tool.reveal(node, cx));
            }
            Err(words) => self.notify(
                Level::Info,
                format!("Not found in {}", info.name),
                Some(words),
                cx,
            ),
        }
    }

    /// `weep/database/import-data`: a file imported into the selected table,
    /// or a new table of the selected schema (revisit step 13).
    fn database_import_data(
        &mut self,
        _: &DatabaseImportData,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.database_verb(Verb::ImportData, window, cx);
    }

    /// `weep/database/open-connections`: the connections file in the
    /// editor, written first where the workspace has none.
    fn database_open_connections(
        &mut self,
        _: &DatabaseOpenConnections,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let scope = self
            .databases
            .tool
            .read(cx)
            .selected_scope()
            .unwrap_or(Scope::Workspace);
        let files = match self.databases.store.read(cx).files(scope) {
            Some(files) if scope == Scope::Workspace || files.shared.read().is_file() => files,
            _ => Files::workspace(&self.root),
        };
        // Fleet's folder's file is opened as `.weep`'s copy, the file WEEP
        // writes, never edited in place.
        match files.shared.carry_forward() {
            Ok(false) => {}
            Ok(true) => {
                self.databases
                    .store
                    .update(cx, |store, cx| store.reload_now(cx));
                self.files_changed(cx);
            }
            Err(e) => {
                let message = format!("{}: {e}", files.shared.write.display());
                self.notify_error("Cannot write the connections file", message, cx);
                return;
            }
        }
        let path = files.shared.write.clone();
        if !path.exists() {
            let top = top_files(&self.root);
            let names = top
                .iter()
                .chain(self.file_index.entries())
                .map(String::as_str);
            let text = skeleton(&self.root, names);
            if let Err(e) = files.shared.write(&text) {
                let message = format!("{}: {e}", path.display());
                self.notify_error("Cannot write the connections file", message, cx);
                return;
            }
            self.databases
                .store
                .update(cx, |store, cx| store.reload_now(cx));
            self.files_changed(cx);
        }
        self.open_path(path, false, cx);
        self.focus_active_editor(cx);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_tools_wait_for_something_of_a_database() {
        let shown = |files: &[&str]| shows(files.iter().copied(), false);
        assert!(!shown(&[]));
        assert!(!shown(&[
            "src/main.rs",
            "Cargo.toml",
            "notes.md",
            "db",
            "sql"
        ]));
        assert!(shown(&["src/main.rs", "migrations/001_init.sql"]));
        assert!(shown(&["QUERY.SQL"]));
        assert!(shown(&["data/shop.sqlite"]));
        assert!(shown(&["shop.sqlite3"]));
        assert!(shown(&["shop.db"]));
        assert!(shown(&["lake.duckdb"]));
        // Not a database's: the name only contains one of the endings.
        assert!(!shown(&["shop.db.bak", "sqlite.txt", "a.dbf", "x.sqlx"]));
        // The connections file alone is enough.
        assert!(shows(std::iter::empty(), true));
    }

    #[test]
    fn an_ignored_database_file_below_the_root_counts() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("src/main.rs"), "").unwrap();
        assert!(!ignored_database_file(root));
        // Rails' default, at depth 2.
        std::fs::create_dir_all(root.join("db")).unwrap();
        std::fs::write(root.join("db/development.sqlite3"), "").unwrap();
        assert!(ignored_database_file(root));
        std::fs::remove_file(root.join("db/development.sqlite3")).unwrap();
        // Not below the depth, nor in a build's or a package manager's
        // folder, nor in a cache folder.
        std::fs::create_dir_all(root.join("a/b/c")).unwrap();
        std::fs::write(root.join("a/b/c/deep.db"), "").unwrap();
        std::fs::create_dir_all(root.join("node_modules/x")).unwrap();
        std::fs::write(root.join("node_modules/x/test.db"), "").unwrap();
        std::fs::create_dir_all(root.join("cache")).unwrap();
        std::fs::write(root.join("cache/CACHEDIR.TAG"), "").unwrap();
        std::fs::write(root.join("cache/c.duckdb"), "").unwrap();
        assert!(!ignored_database_file(root));
        std::fs::write(root.join("a/b/shop.duckdb"), "").unwrap();
        assert!(ignored_database_file(root));
        // `among` takes it whatever the index says.
        assert!(DatabaseFiles::among(root, &[]).database);
    }

    #[test]
    fn goto_lists_the_packs_actions_only_where_they_have_something() {
        use crate::keymap::ACTION_IDS;
        let listed = |databases: bool, tables: bool| -> Vec<&str> {
            let hidden = hidden(databases, tables);
            ACTION_IDS
                .iter()
                .copied()
                .filter(|id| !hidden.iter().any(|start| id.starts_with(start)))
                .filter(|id| {
                    [ACTIONS, TABLE_ACTIONS, GRID_ACTIONS]
                        .iter()
                        .any(|start| id.starts_with(start))
                })
                .collect()
        };
        // Nothing of the pack: none of its actions, the grid's and the
        // CSV table's included.
        assert_eq!(listed(false, false), [] as [&str; 0]);
        // A CSV file alone: its table and the grid, no database action.
        let csv = listed(false, true);
        assert!(csv.contains(&"weep/csv/toggle-table") && csv.contains(&"weep/grid/copy"));
        assert!(!csv.iter().any(|id| id.starts_with(ACTIONS)));
        // A database alone: its tools and the grid of a result, no CSV action.
        let db = listed(true, false);
        assert!(db.contains(&"weep/database/run") && db.contains(&"weep/grid/submit"));
        assert!(!db.iter().any(|id| id.starts_with(TABLE_ACTIONS)));
        // Every id of the pack is under one of the three starts.
        let own = ACTION_IDS.iter().filter(|id| id.starts_with("weep/"));
        // 37, and the revisit's step 9's open-ddl and reveal.
        // Step 14's `weep/database/mcp/write-config` is one of them.
        // Step 11's `weep/database/history` too.
        // Step 12's seven connection actions.
        // 37, and the revisit's step 13's 7 (the export menu and its four
        // new formats, the two imports), and step 17's two copies.
        // Step 18's two plans.
        assert_eq!(listed(true, true).len(), 59);
        assert!(own.count() >= 59);
        assert!(has_table_file(["src/main.rs", "data/rows.csv"]));
        assert!(has_table_file(["data/rows.parquet"]));
        assert!(has_table_file(["book.xlsx"]));
        assert!(has_table_file(["rows.TSV"]));
        assert!(!has_table_file(["csv", "rows.csv.bak", "notes.txt"]));
    }

    #[test]
    fn a_database_file_names_its_driver() {
        assert_eq!(database_file("shop.db"), Some(Driver::Sqlite));
        assert_eq!(database_file("a/b/shop.SQLite"), Some(Driver::Sqlite));
        assert_eq!(database_file("lake.duckdb"), Some(Driver::Duckdb));
        assert_eq!(database_file("query.sql"), None);
        assert_eq!(database_file("Makefile"), None);
    }

    #[test]
    fn a_new_connections_file_lists_the_databases_found() {
        let root = Path::new("/work/shop");
        let text = skeleton(
            root,
            ["src/main.rs", "data/shop.db", "lake.duckdb", "data/shop.db"],
        );
        let file = weep_db::SharedFile::parse(&text).unwrap();
        let rows: Vec<(&str, &Driver, Option<&str>)> = file
            .connections
            .iter()
            .map(|c| (c.name.as_str(), &c.driver, c.file.as_deref()))
            .collect();
        assert_eq!(
            rows,
            [
                ("shop.db", &Driver::Sqlite, Some("data/shop.db")),
                ("lake.duckdb", &Driver::Duckdb, Some("lake.duckdb")),
            ]
        );
        // WEEP's own rows have an id, and the first one says the format.
        assert!(file.connections.iter().all(|c| !c.id.is_empty()));
        assert!(file.connections[0]
            .comment
            .as_deref()
            .is_some_and(|c| c.contains("keyring")));
        assert_eq!(file.connections[1].comment, None);
        assert!(file.problems().is_empty());
        assert!(file.leaks().is_empty());
    }

    #[test]
    fn a_new_connections_file_without_a_database_names_no_file() {
        let text = skeleton(Path::new("/work/site"), ["index.html", "query.sql"]);
        let file = weep_db::SharedFile::parse(&text).unwrap();
        assert_eq!(file.connections.len(), 1);
        let example = &file.connections[0];
        assert_eq!(example.name, "example");
        // In memory: connecting creates nothing on disk.
        assert_eq!(
            example.target(Path::new("/work/site"), None),
            Ok(weep_db::Target::Memory)
        );
        assert!(example.comment.is_some());
    }

    #[test]
    fn a_skeleton_stops_at_a_few_rows() {
        let names: Vec<String> = (0..30).map(|n| format!("d{n:02}.sqlite")).collect();
        let text = skeleton(Path::new("/w"), names.iter().map(String::as_str));
        let file = weep_db::SharedFile::parse(&text).unwrap();
        assert_eq!(file.connections.len(), SKELETON_ROWS);
    }

    #[test]
    fn an_ssh_prompt_names_what_ssh_asked_for() {
        assert_eq!(
            ssh_secret_label("SSH asks: Enter passphrase for key '/home/ann/.ssh/id'"),
            "SSH key passphrase"
        );
        assert_eq!(
            ssh_secret_label("SSH did not take it: ann@bastion's password"),
            "SSH password"
        );
    }

    #[test]
    fn test_connection_says_what_answered() {
        let server = weep_db::ServerInfo {
            product: "SQLite".into(),
            version: "3.50.2".into(),
            ..weep_db::ServerInfo::default()
        };
        let encrypted = weep_db::ServerInfo {
            product: "PostgreSQL".into(),
            version: "17.12".into(),
            tls: Some("TLS 1.3".into()),
            tunnel: Some("bastion".into()),
        };
        assert_eq!(
            tested_words("vault", &Ok((encrypted, Duration::from_millis(3))))
                .1
                .as_str(),
            "PostgreSQL 17.12 (TLS 1.3, SSH bastion), answered in 3.0 ms"
        );
        assert_eq!(
            tested_words("shop", &Ok((server, Duration::from_micros(2400)))),
            (
                "Connected to shop".to_string(),
                "SQLite 3.50.2, answered in 2.4 ms".to_string()
            )
        );
        assert_eq!(
            tested_words("pg", &Err("[28P01] password authentication failed".into())),
            (
                "Cannot connect to pg".to_string(),
                "[28P01] password authentication failed".to_string()
            )
        );
    }

    #[test]
    fn the_password_dialog_offers_only_what_it_can_keep() {
        assert!(keep_label(Keep::Keyring).is_some());
        assert!(keep_label(Keep::Memory).is_some());
        assert_eq!(keep_label(Keep::Nowhere), None);
    }
}
