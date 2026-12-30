//! The connection form (the revisit's step 12, decision 12 of
//! `docs/databases.md`): a connection made or edited in an editor tab,
//! never in a modal dialog. Its logic is `weep_db::form` (tested there);
//! this is its view in both skins.
//!
//! - **The driver** is a row of chips, one per row of `weep_db::form::DRIVERS`,
//!   so a new driver needs nothing here. A file database has its file (with
//!   a browse button, the platform's file picker) or memory; a server its
//!   host, port, database, user and password. The fields or one URL: the
//!   chips "Fields" and "URL" switch, and each follows the other.
//! - **The password** is a masked field. On Save it goes where the
//!   connection's `savePassword` says (the keyring, WEEP's memory until it
//!   quits, or nowhere), never to a file (decision 2). A password typed into
//!   the URL is cut out of it into the password field.
//! - **Encryption and the tunnel** (a server's): the mode as chips in the
//!   words of the driver's own client (libpq's `sslmode`, MySQL's
//!   `--ssl-mode`), and where it encrypts, the CA, client certificate and key
//!   files; "Through SSH" and, where it is ticked, the SSH host (an alias of
//!   `~/.ssh/config` too), port, user, how the user is known (the agent and
//!   OpenSSH's own configuration, a key file, a password) and the local
//!   port. No secret is a field: an SSH passphrase or password is asked at
//!   the connect (the store's prompt) and kept as the password is.
//! - **Options**: transactions, read-only, the idle disconnect; and where
//!   the connection is kept (the workspace's file or WEEP's config folder).
//! - **Test Connection** opens the form's values on the side, saved or not,
//!   and shows the result in the form. **Save** writes the shared
//!   file and its `.local` twin through `weep_db::form::save` (only what
//!   differs from the default; every key the form does not show kept).
//!   **Delete** asks first (the workspace's question).
//! - **A hand edit shows**: when the store reads the files again, the
//!   values the user has not changed take the file's
//!   (`weep_db::form::Draft::rebase`); a connection gone from its file says
//!   so, and Save adds it again.
//!
//! Fleet has no such form: its look is the Settings tab's (the label
//! column, 24 px controls, the dialog's fields, check boxes and buttons),
//! its two sizes WEEP's own estimates ([`FORM_WIDTH`], [`LABEL_WIDTH`],
//! `docs/fleet-probe.md`). The tui skin draws it on whole cells: a label
//! column of [`LABEL_COLS`], `[chips]`, `[x]` boxes and `[ buttons ]`.

use crate::assets::icon;
use crate::database_store::{ConnectionId, DatabaseStore, Scope, StoreEvent};
use crate::dialog::{self, ButtonKind};
use crate::focus_cycle::{self, FocusNext, FocusPrev};
use crate::input::{InputEvent, TextInput};
use crate::label::wrapped;
use crate::skin::{self, Cell, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, AnyElement, App, Context, ElementId, Entity, EventEmitter, FocusHandle,
    Focusable, FontWeight, PathPromptOptions, Pixels, ScrollHandle, SharedString, Size,
    Subscription, Task, Window,
};
use std::collections::HashMap;
use std::path::PathBuf;
use std::time::Duration;
use weep_db::form::{self, Draft, Field, Place, Problem, SaveError, DRIVERS};
use weep_db::secrets::{self, Keep, Keyring};
use weep_db::session::{Event, Open, Worker};
use weep_db::{
    Auth, Connection, Driver, Local, SavePassword, ServerInfo, SshAuth, SslMode, Target,
    Transactions,
};

/// The form's column (estimate: the Keymap tab's field is 556).
pub const FORM_WIDTH: f32 = 560.;
/// The label column (estimate: "Disconnect when idle" at 13 px).
pub const LABEL_WIDTH: f32 = 150.;
/// The tui skin's label column, in cells.
pub const LABEL_COLS: usize = 22;
/// The tui skin's fields, in cells (at most).
pub const FIELD_COLS: usize = 48;

/// What the form asks of the workspace.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ConnectionFormEvent {
    /// Saved: the files changed (the tools' visibility follows them).
    Saved(ConnectionId),
    Invalid(FocusHandle),
    /// Delete was pressed: the workspace asks first.
    Delete(ConnectionId),
    /// Test Connection's tunnel needs a passphrase or a password: the
    /// workspace asks with the connect's own prompt and answers with
    /// [`ConnectionForm::secret_entered`] or
    /// [`ConnectionForm::asking_cancelled`]. `refused`: what `ssh` asked.
    SshSecret {
        name: String,
        keep: Keep,
        refused: String,
    },
    /// Test Connection's SSH host is not in the user's known hosts: the
    /// workspace asks the connect's question and answers with
    /// [`ConnectionForm::host_answered`].
    HostKey {
        name: String,
        message: String,
    },
}

/// A Test Connection that waits for the user's answer to a question.
struct Waiting {
    open: Open,
    /// The host key the user is asked about (`ssh-ed25519 SHA256:...`).
    seen: Option<String>,
}

/// The text fields, one input each.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
enum Input {
    Name,
    Url,
    File,
    Host,
    Port,
    Database,
    User,
    Password,
    AutoDisconnect,
    SslCa,
    SslCert,
    SslKey,
    SshHost,
    SshPort,
    SshUser,
    SshKey,
    SshLocalPort,
}

impl Input {
    const ALL: [Input; 17] = [
        Input::Name,
        Input::Url,
        Input::File,
        Input::Host,
        Input::Port,
        Input::Database,
        Input::User,
        Input::Password,
        Input::AutoDisconnect,
        Input::SslCa,
        Input::SslCert,
        Input::SslKey,
        Input::SshHost,
        Input::SshPort,
        Input::SshUser,
        Input::SshKey,
        Input::SshLocalPort,
    ];

    fn field(self) -> Option<Field> {
        Some(match self {
            Input::Name => Field::Name,
            Input::Url => Field::Url,
            Input::File => Field::File,
            Input::Host => Field::Host,
            Input::Port => Field::Port,
            Input::Database => Field::Database,
            Input::User => Field::User,
            Input::AutoDisconnect => Field::AutoDisconnect,
            // A certificate without its key is the pair's problem.
            Input::SslCert | Input::SslKey => Field::SslCert,
            Input::SshHost => Field::SshHost,
            Input::SshPort => Field::SshPort,
            Input::SshKey => Field::SshKey,
            Input::SshLocalPort => Field::SshLocalPort,
            Input::Password | Input::SslCa | Input::SshUser => return None,
        })
    }

    fn correction(field: Field, draft: &Draft) -> Option<Self> {
        if field == Field::SslCert && !draft.ssl_cert.trim().is_empty() {
            return Some(Self::SslKey);
        }
        Self::ALL
            .into_iter()
            .find(|input| input.field() == Some(field))
    }

    /// The draft's text for this field.
    fn text(self, draft: &Draft) -> String {
        match self {
            Input::Name => draft.name.clone(),
            Input::Url => draft.url.clone(),
            Input::File => draft.file.clone(),
            Input::Host => draft.host.clone(),
            Input::Port => draft.port.clone(),
            Input::Database => draft.database.clone(),
            Input::User => draft.user.clone(),
            Input::AutoDisconnect => draft.auto_disconnect.clone(),
            Input::SslCa => draft.ssl_ca.clone(),
            Input::SslCert => draft.ssl_cert.clone(),
            Input::SslKey => draft.ssl_key.clone(),
            Input::SshHost => draft.ssh_host.clone(),
            Input::SshPort => draft.ssh_port.clone(),
            Input::SshUser => draft.ssh_user.clone(),
            Input::SshKey => draft.ssh_key.clone(),
            Input::SshLocalPort => draft.ssh_local_port.clone(),
            Input::Password => String::new(),
        }
    }
}

/// The latest result for the current form values.
#[derive(Clone, Debug, PartialEq)]
enum Said {
    Testing,
    Tested(Result<(ServerInfo, Duration), String>),
    Saved(String),
    Error(String),
}

pub(crate) fn server_reply(server: &ServerInfo, took: Duration) -> String {
    let mut what = format!("{} {}", server.product, server.version)
        .trim()
        .to_string();
    if let Some(link) = server.link() {
        what = format!("{what} ({link})");
    }
    let elapsed = if took < Duration::from_micros(100) {
        "<0.1".to_string()
    } else {
        format!("{:.1}", took.as_secs_f64() * 1000.)
    };
    format!("{what}, answered in {elapsed} ms")
}

fn tested_text(result: &Result<(ServerInfo, Duration), String>) -> String {
    match result {
        Ok((server, took)) => format!("Connected: {}", server_reply(server, *took)),
        Err(error) => format!("Cannot connect: {error}"),
    }
}

/// Where a place's files are, as the store names it.
pub fn scope_of(place: Place) -> Scope {
    match place {
        Place::Workspace => Scope::Workspace,
        Place::User => Scope::User,
    }
}

pub fn place_of(scope: Scope) -> Place {
    match scope {
        Scope::Workspace => Place::Workspace,
        Scope::User => Place::User,
    }
}

pub struct ConnectionForm {
    store: Entity<DatabaseStore>,
    /// The workspace's folder: where a new connection's relative file is.
    root: PathBuf,
    /// The connection edited (none: a new one).
    editing: Option<ConnectionId>,
    /// The values as last read from the files (or the new form's).
    base: Draft,
    draft: Draft,
    /// The connection is no longer in its file.
    gone: bool,
    inputs: HashMap<Input, Entity<TextInput>>,
    problems: Vec<Problem>,
    said: Option<Said>,
    testing: Option<Task<()>>,
    /// Test Connection asked the user something (the tunnel's secret, an
    /// unknown host) and waits.
    waiting: Option<Waiting>,
    /// The tunnel's secret typed for Test Connection in this form, and
    /// whether to keep it (the prompt's check box), until it is refused.
    ssh_typed: Option<(String, bool)>,
    /// The keyring answered the last read of the tunnel's secret.
    keyring_works: bool,
    focus_handle: FocusHandle,
    /// The chips', check boxes' and buttons' focus, by name.
    stops: HashMap<&'static str, FocusHandle>,
    /// Tab's order, as the last render laid the stops out.
    order: Vec<FocusHandle>,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
}

impl EventEmitter<ConnectionFormEvent> for ConnectionForm {}

impl Focusable for ConnectionForm {
    fn focus_handle(&self, _cx: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

impl ConnectionForm {
    /// A form for a new connection of `driver` (the first row's where none
    /// is named), or for the connection `editing`.
    pub fn new(
        store: Entity<DatabaseStore>,
        root: PathBuf,
        editing: Option<ConnectionId>,
        driver: Option<Driver>,
        cx: &mut Context<Self>,
    ) -> Self {
        let draft = match &editing {
            Some(id) => Self::read(&store, id, cx)
                .unwrap_or_else(|| Draft::new(Driver::Sqlite, place_of(id.scope))),
            None => {
                let driver = driver.unwrap_or_else(|| Driver::from(DRIVERS[0].id.to_string()));
                let mut draft = Draft::new(driver, Place::Workspace);
                draft.url = draft.url_text();
                draft
            }
        };
        let mut subscriptions = vec![cx.subscribe(&store, |this, _, event: &StoreEvent, cx| {
            if let StoreEvent::Connections = event {
                this.files_changed(cx);
            }
        })];
        let mut inputs = HashMap::new();
        for which in Input::ALL {
            let input = cx.new(|cx| {
                let mut input = TextInput::new("", cx);
                input.pass_tab = true;
                input.masked = which == Input::Password;
                input.set_text_at_end(&which.text(&draft), cx);
                input
            });
            subscriptions.push(
                cx.subscribe(&input, move |this, _, event: &InputEvent, cx| match event {
                    InputEvent::Changed => this.typed(which, cx),
                    InputEvent::Submit { .. } => this.save(cx),
                    InputEvent::Cancel | InputEvent::Tab { .. } => {}
                }),
            );
            inputs.insert(which, input);
        }
        let mut this = ConnectionForm {
            store,
            root,
            gone: false,
            editing,
            base: draft.clone(),
            draft,
            inputs,
            problems: Vec::new(),
            said: None,
            testing: None,
            waiting: None,
            ssh_typed: None,
            keyring_works: false,
            focus_handle: cx.focus_handle(),
            stops: HashMap::new(),
            order: Vec::new(),
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
        };
        this.placeholders(cx);
        this
    }

    /// A connection's values as the store last read them.
    fn read(store: &Entity<DatabaseStore>, id: &ConnectionId, cx: &App) -> Option<Draft> {
        let store = store.read(cx);
        let connection = store.connection(id)?;
        Some(Draft::of(connection, store.local(id), place_of(id.scope)))
    }

    /// The connection the form edits, if it is in a file.
    pub fn editing(&self) -> Option<&ConnectionId> {
        self.editing.as_ref()
    }

    /// The connection is known by another key now (a connection known by
    /// its name was renamed).
    pub fn set_editing(&mut self, id: ConnectionId, cx: &mut Context<Self>) {
        self.editing = Some(id);
        cx.notify();
    }

    /// The tab's title.
    pub fn title(&self) -> String {
        match (&self.editing, self.base.name.trim()) {
            (None, _) => "New Connection".to_string(),
            (Some(id), "") => id.key.clone(),
            (Some(_), name) => name.to_string(),
        }
    }

    /// The first field, for the workspace to focus when the tab opens.
    pub fn first_field(&self, cx: &App) -> FocusHandle {
        self.inputs[&Input::Name].read(cx).focus_handle(cx)
    }

    fn input_text(&self, which: Input, cx: &App) -> String {
        self.inputs[&which].read(cx).text().to_string()
    }

    /// Puts the draft's text in each field that does not hold it already
    /// (the one being typed in keeps its caret).
    fn show_draft(&mut self, cx: &mut Context<Self>) {
        for which in Input::ALL {
            if which == Input::Password {
                continue;
            }
            let text = which.text(&self.draft);
            let input = self.inputs[&which].clone();
            if input.read(cx).text() != text {
                input.update(cx, |input, cx| input.set_text_at_end(&text, cx));
            }
        }
        self.placeholders(cx);
        cx.notify();
    }

    /// The placeholders that follow the driver and the connection.
    fn placeholders(&mut self, cx: &mut Context<Self>) {
        let port = self
            .draft
            .row()
            .and_then(|row| row.port)
            .map(|port| port.to_string())
            .unwrap_or_default();
        let name = match &self.editing {
            Some(_) => String::new(),
            None => "from the file or the host".to_string(),
        };
        let password = if self.editing.is_some() {
            "unchanged"
        } else {
            ""
        };
        let texts = [
            (Input::Name, name),
            (Input::Port, port),
            (Input::Host, "localhost".to_string()),
            (Input::Database, "the user's".to_string()),
            (Input::User, "the system's".to_string()),
            (Input::Password, password.to_string()),
            (Input::AutoDisconnect, "never".to_string()),
            (
                Input::File,
                "relative to the workspace, or absolute".to_string(),
            ),
            (Input::SslCa, "the system's roots".to_string()),
            (Input::SslCert, "none".to_string()),
            (Input::SslKey, "none".to_string()),
            (
                Input::SshHost,
                "a host, or an alias of ~/.ssh/config".to_string(),
            ),
            (Input::SshPort, "22, or the config's".to_string()),
            (Input::SshUser, "the config's, or the system's".to_string()),
            (Input::SshKey, "~/.ssh/id_ed25519".to_string()),
            (Input::SshLocalPort, "any free one".to_string()),
        ];
        for (which, text) in texts {
            self.inputs[&which].update(cx, |input, cx| input.set_placeholder(text, cx));
        }
    }

    /// A field's text changed.
    fn typed(&mut self, which: Input, cx: &mut Context<Self>) {
        self.clear_result();
        let text = || self.input_text(which, cx);
        match which {
            Input::Password => return cx.notify(),
            Input::Url => {
                if let Some(password) = self.draft.set_url(&text()) {
                    self.inputs[&Input::Password]
                        .update(cx, |input, cx| input.set_text_at_end(&password, cx));
                    self.said = Some(Said::Error(
                        "The URL's password was moved to the password field: no file keeps it"
                            .to_string(),
                    ));
                }
            }
            Input::Name => self.draft.name = text(),
            Input::File => self.draft.file = text(),
            Input::Host => self.draft.host = text(),
            Input::Port => self.draft.port = text(),
            Input::Database => self.draft.database = text(),
            Input::User => self.draft.user = text(),
            Input::AutoDisconnect => self.draft.auto_disconnect = text(),
            Input::SslCa => self.draft.ssl_ca = text(),
            Input::SslCert => self.draft.ssl_cert = text(),
            Input::SslKey => self.draft.ssl_key = text(),
            Input::SshHost => self.draft.ssh_host = text(),
            Input::SshPort => self.draft.ssh_port = text(),
            Input::SshUser => self.draft.ssh_user = text(),
            Input::SshKey => self.draft.ssh_key = text(),
            Input::SshLocalPort => self.draft.ssh_local_port = text(),
        }
        if matches!(
            which,
            Input::File | Input::Host | Input::Port | Input::Database
        ) {
            self.draft.fields_changed();
        }
        // A field with a problem is checked again as it is typed in.
        if !self.problems.is_empty() {
            self.problems = self.draft.check();
        }
        self.show_draft(cx);
    }

    /// The store read the files again: what the user left alone follows.
    fn files_changed(&mut self, cx: &mut Context<Self>) {
        let Some(id) = self.editing.clone() else {
            return;
        };
        match Self::read(&self.store, &id, cx) {
            Some(new) => {
                self.gone = false;
                if new != self.base {
                    self.clear_result();
                    self.draft.rebase(&self.base, &new);
                    self.base = new;
                    self.show_draft(cx);
                }
            }
            None => {
                if !self.gone {
                    self.clear_result();
                    self.gone = true;
                    cx.notify();
                }
            }
        }
    }

    fn edit(&mut self, change: impl FnOnce(&mut Draft), cx: &mut Context<Self>) {
        self.clear_result();
        change(&mut self.draft);
        if !self.problems.is_empty() {
            self.problems = self.draft.check();
        }
        self.show_draft(cx);
    }

    fn clear_result(&mut self) {
        self.testing = None;
        self.waiting = None;
        self.said = None;
    }

    fn validate(&mut self, cx: &mut Context<Self>) -> bool {
        self.clear_result();
        self.problems = self.draft.check();
        let Some(problem) = self.problems.first() else {
            return true;
        };
        if Skin::current(cx) != Skin::Tui {
            if let Some(input) = Input::correction(problem.field, &self.draft) {
                let handle = self.inputs[&input].read(cx).focus_handle(cx);
                focus_cycle::request_reveal(&handle);
                cx.emit(ConnectionFormEvent::Invalid(handle));
            }
        }
        cx.notify();
        false
    }

    // ---- the buttons ----------------------------------------------------

    /// The files and the user's part the form's values would be written
    /// into: where the connection is now, and where it goes.
    fn base_row(&self, cx: &App) -> (Connection, Local, PathBuf) {
        let store = self.store.read(cx);
        match &self.editing {
            Some(id) => {
                let root = store
                    .files(id.scope)
                    .map(|files| files.root)
                    .unwrap_or_else(|| self.root.clone());
                (
                    store.connection(id).cloned().unwrap_or_default(),
                    store.local(id).cloned().unwrap_or_default(),
                    root,
                )
            }
            None => (Connection::default(), Local::default(), self.root.clone()),
        }
    }

    /// Test Connection: the form's values opened on the side, saved or not.
    fn test(&mut self, cx: &mut Context<Self>) {
        if !self.validate(cx) {
            return;
        }
        let (base, local, read_root) = self.base_row(cx);
        let Some(files) = self.store.read(cx).files(scope_of(self.draft.place)) else {
            self.said = Some(Said::Error("WEEP has no config folder here".to_string()));
            cx.notify();
            return;
        };
        let (connection, local) = match self.draft.apply(&base, &local, &read_root, &files.root) {
            Ok(row) => row,
            Err(problems) => {
                self.problems = problems;
                cx.notify();
                return;
            }
        };
        let target = match connection.target(&files.root, Some(&local)) {
            Ok(target) => target,
            Err(e) => {
                self.said = Some(Said::Tested(Err(e)));
                cx.notify();
                return;
            }
        };
        let auth = crate::database_store::effective_auth(&connection.driver, &local);
        let typed = self.input_text(Input::Password, cx);
        let account = match &target {
            Target::Server(server) => Some(secrets::keyring_account(server)),
            _ => None,
        };
        // No password typed: the one kept for the connection, if any.
        let kept = match (&self.editing, &account) {
            (Some(id), Some(account))
                if typed.is_empty()
                    && auth == Auth::Password
                    && local.save_password == SavePassword::Forever =>
            {
                Some((
                    cx.read_credentials(&secrets::keyring_url(&id.key)),
                    account.clone(),
                ))
            }
            _ => None,
        };
        let store = self.store.read(cx);
        let remembered = self
            .editing
            .as_ref()
            .and_then(|id| store.remembered(&id.key));
        // The tunnel's secret as a connect finds it: typed in this form,
        // kept in this run's memory, else the keyring's (read below).
        let ssh = match &target {
            Target::Server(server) => server.ssh.clone(),
            _ => None,
        };
        let ssh_secret = ssh.as_ref().and_then(|_| {
            self.ssh_typed
                .as_ref()
                .map(|(secret, _)| secret.clone())
                .or_else(|| {
                    self.editing
                        .as_ref()
                        .and_then(|id| store.remembered_ssh(&id.key))
                })
        });
        let ssh_kept = match (&self.editing, &ssh) {
            (Some(id), Some(ssh))
                if ssh_secret.is_none() && local.save_password == SavePassword::Forever =>
            {
                Some((
                    cx.read_credentials(&secrets::ssh_keyring_url(&id.key)),
                    secrets::ssh_account(ssh),
                ))
            }
            _ => None,
        };
        let open = Open {
            driver: connection.driver.clone(),
            target,
            options: connection.options.clone(),
            auth,
            password: (!typed.is_empty()).then_some(typed).or(remembered),
            ssh_secret,
            home: Some(files.root.clone()),
        };
        self.said = Some(Said::Testing);
        cx.notify();
        self.testing = Some(cx.spawn(async move |this, cx| {
            let mut open = open;
            if let (None, Some((read, account))) = (&open.password, kept) {
                if let Ok(entry) = read.await {
                    let entry = entry
                        .map(|(user, bytes)| (user, String::from_utf8_lossy(&bytes).into_owned()));
                    if let Keyring::Found(password) = secrets::found_in_keyring(entry, &account) {
                        open.password = Some(password);
                    }
                }
            }
            let mut works = None;
            if let Some((read, account)) = ssh_kept {
                let read = read.await;
                works = Some(read.is_ok());
                if let Ok(entry) = read {
                    let entry = entry
                        .map(|(user, bytes)| (user, String::from_utf8_lossy(&bytes).into_owned()));
                    if let Keyring::Found(secret) = secrets::found_in_keyring(entry, &account) {
                        open.ssh_secret = Some(secret);
                    }
                }
            }
            let _ = this.update(cx, |this, cx| {
                if let Some(works) = works {
                    this.keyring_works = works;
                }
                this.run_test(open, cx);
            });
        }));
    }

    /// Opens `open` on the side and says what answered, or asks the
    /// connect's questions (`workspace/databases.rs`, the same dialogs and
    /// answers as a connect's): the tunnel's passphrase or password, an SSH
    /// host not yet known.
    fn run_test(&mut self, open: Open, cx: &mut Context<Self>) {
        self.said = Some(Said::Testing);
        cx.notify();
        self.testing = Some(cx.spawn(async move |this, cx| {
            let tried = open.clone();
            let result = cx.background_spawn(async move { test_open(open) }).await;
            let _ = this.update(cx, |this, cx| {
                this.testing = None;
                this.tested(tried, result, cx);
                cx.notify();
            });
        }));
    }

    fn tested(
        &mut self,
        open: Open,
        result: Result<(ServerInfo, Duration), weep_db::Error>,
        cx: &mut Context<Self>,
    ) {
        let name = self.shown_name();
        match result {
            Ok(answered) => {
                // The tunnel took a typed secret: kept as a connect keeps it.
                if let (Some(id), Some((secret, true)), Some(ssh)) =
                    (&self.editing, &self.ssh_typed, ssh_of(&open))
                {
                    let keep = self.keep_for_ssh();
                    let account = secrets::ssh_account(&ssh);
                    let (key, secret) = (id.key.clone(), secret.clone());
                    self.store.update(cx, |store, cx| {
                        store.keep_ssh_secret(&key, &account, keep, &secret, cx)
                    });
                }
                self.said = Some(Said::Tested(Ok(answered)));
            }
            Err(e) if e.kind == weep_db::ErrorKind::SshSecret => {
                // What the tunnel refused is forgotten, then asked again.
                self.ssh_typed = None;
                let keep = self.keep_for_ssh();
                self.waiting = Some(Waiting { open, seen: None });
                cx.emit(ConnectionFormEvent::SshSecret {
                    name,
                    keep,
                    refused: e.message,
                });
            }
            Err(e) if e.kind == weep_db::ErrorKind::HostUnknown => {
                self.waiting = Some(Waiting {
                    open,
                    seen: e.code.clone(),
                });
                cx.emit(ConnectionFormEvent::HostKey {
                    name,
                    message: e.message,
                });
            }
            Err(e) => self.said = Some(Said::Tested(Err(e.to_string()))),
        }
    }

    /// The name the questions call the connection by: the form's.
    fn shown_name(&self) -> String {
        let name = self.draft.name.trim();
        if name.is_empty() {
            "the new connection".to_string()
        } else {
            name.to_string()
        }
    }

    /// Where a typed SSH secret would be kept: as a connect keeps it, by
    /// the connection's `savePassword`, for a connection in its file; a
    /// new one's is kept nowhere (it has no key yet).
    fn keep_for_ssh(&self) -> Keep {
        if self.editing.is_none() {
            return Keep::Nowhere;
        }
        secrets::after_connect(self.draft.save_password, self.keyring_works)
    }

    /// The prompt's answer: Test Connection again with the tunnel's
    /// secret; `keep` is the prompt's check box.
    pub fn secret_entered(&mut self, secret: String, keep: bool, cx: &mut Context<Self>) {
        let Some(mut waiting) = self.waiting.take() else {
            return;
        };
        waiting.open.ssh_secret = Some(secret.clone());
        self.ssh_typed = Some((secret, keep));
        self.run_test(waiting.open, cx);
    }

    /// The host question's answer: on yes the key the user was shown goes
    /// into their known hosts (`weep_db::ssh::trust`, as a connect's) and
    /// Test Connection goes on.
    pub fn host_answered(&mut self, trust: bool, cx: &mut Context<Self>) {
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        let (Some(seen), Some(ssh), true) = (waiting.seen.clone(), ssh_of(&waiting.open), trust)
        else {
            self.waiting = Some(waiting);
            self.asking_cancelled(cx);
            return;
        };
        self.said = Some(Said::Testing);
        cx.notify();
        self.testing = Some(cx.spawn(async move |this, cx| {
            let trusted = cx
                .background_spawn(async move { weep_db::ssh::trust(&ssh, &seen) })
                .await;
            let _ = this.update(cx, |this, cx| match trusted {
                Ok(_) => this.run_test(waiting.open, cx),
                Err(e) => {
                    this.testing = None;
                    this.said = Some(Said::Tested(Err(e.to_string())));
                    cx.notify();
                }
            });
        }));
    }

    /// The question was closed without an answer: nothing is tested.
    pub fn asking_cancelled(&mut self, cx: &mut Context<Self>) {
        let Some(waiting) = self.waiting.take() else {
            return;
        };
        let words = crate::database_store::cancelled_words(true, waiting.seen.is_some());
        self.said = Some(Said::Tested(Err(words.to_string())));
        cx.notify();
    }

    /// Save: the files written, the password kept where the connection
    /// says, the form now the connection's.
    fn save(&mut self, cx: &mut Context<Self>) {
        if !self.validate(cx) {
            return;
        }
        let place = self.draft.place;
        let store = self.store.read(cx);
        let Some(to) = store.files(scope_of(place)) else {
            self.said = Some(Said::Error("WEEP has no config folder here".to_string()));
            cx.notify();
            return;
        };
        let from = self
            .editing
            .as_ref()
            .and_then(|id| Some((id.key.clone(), store.files(id.scope)?)));
        let existing = from.as_ref().map(|(key, files)| (key.as_str(), files));
        let saved = form::save(&self.draft, existing, &to, &self.root);
        let saved = match saved {
            Ok(saved) => saved,
            Err(SaveError::Fields(problems)) => {
                self.problems = problems;
                cx.notify();
                return;
            }
            Err(SaveError::File(e)) => {
                self.said = Some(Said::Error(e));
                cx.notify();
                return;
            }
        };
        let id = ConnectionId {
            scope: scope_of(place),
            key: saved.key.clone(),
        };
        self.editing = Some(id.clone());
        self.store.update(cx, |store, cx| store.reload_now(cx));
        self.keep_password(&id, cx);
        if let Some(draft) = Self::read(&self.store, &id, cx) {
            self.base = draft.clone();
            self.draft = draft;
        }
        self.gone = false;
        let file = to.shared.write.clone();
        let shown = file
            .strip_prefix(&self.root)
            .map(|p| p.display().to_string())
            .unwrap_or_else(|_| file.display().to_string());
        self.said = Some(Said::Saved(format!("Saved in {shown}")));
        self.show_draft(cx);
        cx.emit(ConnectionFormEvent::Saved(id));
    }

    /// A typed password goes where the connection's `savePassword` says,
    /// once it is in its file: the keyring, WEEP's memory, or nowhere.
    fn keep_password(&mut self, id: &ConnectionId, cx: &mut Context<Self>) {
        let password = self.input_text(Input::Password, cx);
        if password.is_empty() || self.draft.is_file() || self.draft.auth != Auth::Password {
            return;
        }
        self.inputs[&Input::Password].update(cx, |input, cx| input.set_text_at_end("", cx));
        let store = self.store.read(cx);
        let account = store.files(id.scope).and_then(|files| {
            let connection = store.connection(id)?;
            match connection.target(&files.root, store.local(id)) {
                Ok(Target::Server(server)) => Some(secrets::keyring_account(&server)),
                _ => None,
            }
        });
        match self.draft.save_password {
            SavePassword::Forever => {
                if let Some(account) = account {
                    cx.write_credentials(
                        &secrets::keyring_url(&id.key),
                        &account,
                        password.as_bytes(),
                    )
                    .detach();
                }
            }
            SavePassword::UntilRestart => {
                let key = id.key.clone();
                self.store
                    .update(cx, |store, _| store.remember_password(&key, &password));
            }
            SavePassword::Never => {}
        }
    }

    fn browse(&mut self, cx: &mut Context<Self>) {
        let answer = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: None,
        });
        let root = self.root.clone();
        cx.spawn(async move |this, cx| {
            let Ok(Ok(Some(paths))) = answer.await else {
                return;
            };
            let Some(path) = paths.into_iter().next() else {
                return;
            };
            let text = weep_db::connections::store_path(&root, &path);
            let _ = this.update(cx, |this, cx| {
                this.edit(
                    |draft| {
                        draft.file = text;
                        draft.memory = false;
                        draft.fields_changed();
                    },
                    cx,
                );
            });
        })
        .detach();
    }

    fn delete(&mut self, cx: &mut Context<Self>) {
        if let Some(id) = self.editing.clone() {
            cx.emit(ConnectionFormEvent::Delete(id));
        }
    }

    // ---- focus ------------------------------------------------------------

    fn stop_handle(&mut self, name: &'static str, cx: &mut Context<Self>) -> FocusHandle {
        let handle = self
            .stops
            .entry(name)
            .or_insert_with(|| cx.focus_handle())
            .clone();
        self.order.push(handle.clone());
        handle
    }

    fn focus_next(&mut self, _: &FocusNext, window: &mut Window, cx: &mut Context<Self>) {
        focus_cycle::step(&self.order, true, window, cx);
        cx.notify();
    }

    fn focus_prev(&mut self, _: &FocusPrev, window: &mut Window, cx: &mut Context<Self>) {
        focus_cycle::step(&self.order, false, window, cx);
        cx.notify();
    }
}

/// Opens `open` on this thread, waits for its answer and closes it.
fn test_open(open: Open) -> Result<(ServerInfo, Duration), weep_db::Error> {
    let mut worker = Worker::spawn(open, || {});
    // A PostgreSQL connect gives up after 10 s by itself.
    let deadline = std::time::Instant::now() + Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        if let Some(Event::Opened(result)) = worker.wait(Duration::from_millis(250)) {
            worker.close();
            return result;
        }
    }
    worker.close();
    Err(weep_db::Error::new("no answer in 30 s"))
}

/// The tunnel a test goes through, with its key file resolved.
fn ssh_of(open: &Open) -> Option<weep_db::Ssh> {
    match &open.target {
        Target::Server(server) => server.ssh.clone(),
        _ => None,
    }
}

// ---- drawing ----------------------------------------------------------------

/// A chip's look in the Fleet skin: the Settings scope chip's.
fn chip_look(on: bool, focused: bool, theme: &Theme, m: &Metrics) -> gpui::Div {
    let d = div()
        .min_h(px(m.settings_control_height))
        .max_w_full()
        .px(px(m.button_pad_x + m.text_button_pad_x))
        .flex()
        .items_center()
        .flex_shrink_0()
        .rounded(px(m.button_radius))
        .border(px(m.control_border))
        .whitespace_normal()
        .cursor_pointer();
    let d = if on {
        d.border_color(theme.tab_border_selected_focused)
            .bg(theme.tab_bg_selected_focused)
            .text_color(theme.tab_text_selected)
            .font_weight(FontWeight::SEMIBOLD)
    } else {
        d.border_color(theme.input_border)
            .text_color(theme.text_primary)
            .hover(|s| s.bg(theme.list_bg_hovered))
    };
    focus_cycle::ring(d.relative(), focused, m.button_radius, theme, m)
}

impl ConnectionForm {
    /// A row of chips; `pick` runs with the index of the one clicked.
    #[allow(clippy::too_many_arguments)]
    fn chips(
        &mut self,
        names: &'static [&'static str],
        labels: Vec<String>,
        on: usize,
        pick: fn(&mut Draft, usize),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let mut row = div().flex().flex_wrap().items_center();
        row = if tui {
            row.gap_x(px(cell.w))
        } else {
            row.w_full().min_w_0().gap(px(m.settings_scope_chip_gap))
        };
        for (ix, label) in labels.into_iter().enumerate() {
            let name = names[ix];
            let handle = self.stop_handle(name, cx);
            let focused = handle.is_focused(window);
            let (click, press) = (cx.entity(), cx.entity());
            let chip = if tui {
                let d = skin::toggle(ElementId::Name(name.into()), &label, ix == on, &theme, cell);
                focus_cycle::tui_fill(d, focused && ix != on, &theme)
            } else {
                chip_look(ix == on, focused, &theme, &m)
                    .id(ElementId::Name(name.into()))
                    .child(wrapped(SharedString::from(label), None))
            };
            row = row.child(focus_cycle::stop_with_margin(
                chip.on_click(move |_, _, cx| {
                    click.update(cx, |this, cx| this.edit(|d| pick(d, ix), cx))
                }),
                &handle,
                px(if tui { 0. } else { m.focus_outline }),
                move |_, cx| press.update(cx, |this, cx| this.edit(|d| pick(d, ix), cx)),
            ));
        }
        row.into_any_element()
    }

    /// A check box with its label.
    fn check(
        &mut self,
        name: &'static str,
        label: &'static str,
        on: bool,
        toggle: fn(&mut Draft),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let theme = cx.global::<Theme>().clone();
        let m = Metrics::for_window(window, cx);
        let handle = self.stop_handle(name, cx);
        let focused = handle.is_focused(window);
        let (click, press) = (cx.entity(), cx.entity());
        let line = if tui {
            let d = div()
                .id(ElementId::Name(name.into()))
                .flex()
                .whitespace_nowrap()
                .cursor_pointer()
                .child(SharedString::from(format!(
                    "{} {label}",
                    skin::checkbox(on)
                )));
            focus_cycle::tui_fill(d, focused, &theme)
        } else {
            div()
                .id(ElementId::Name(name.into()))
                .min_h(px(m.settings_control_height))
                .max_w_full()
                .flex()
                .items_center()
                .gap(px(m.dialog_check_gap))
                .cursor_pointer()
                .child(focus_cycle::check_ring(
                    dialog::check_box(on, &theme, &m),
                    focused,
                    on,
                    &theme,
                    &m,
                ))
                .child(wrapped(label, None))
        };
        focus_cycle::stop_with_margin(
            line.on_click(move |_, _, cx| click.update(cx, |this, cx| this.edit(toggle, cx))),
            &handle,
            px(if tui { 0. } else { m.focus_outline }),
            move |_, cx| press.update(cx, |this, cx| this.edit(toggle, cx)),
        )
        .into_any_element()
    }

    /// A text field in its frame.
    fn field(
        &mut self,
        which: Input,
        layout: &FormLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let input = self.inputs[&which].clone();
        let handle = input.read(cx).focus_handle(cx);
        self.order.push(handle.clone());
        let focused = handle.is_focused(window);
        let wrong = which
            .field()
            .is_some_and(|f| self.problems.iter().any(|p| p.field == f));
        if tui {
            return div()
                .h(px(cell.h))
                .w(cell.cols(FIELD_COLS))
                .flex_shrink_0()
                .overflow_hidden()
                .bg(theme.input_bg)
                .when(wrong, |d| d.text_color(theme.text_dangerous))
                .child(input)
                .into_any_element();
        }
        let (border, outline) = match (wrong, focused) {
            (true, true) => (
                theme.input_focus_border_error,
                theme.input_focus_outline_error,
            ),
            (true, false) => (theme.input_border_error, theme.input_focus_outline_error),
            (false, true) => (theme.input_focus_border, theme.input_focus_outline),
            (false, false) => (theme.input_border, theme.input_focus_outline),
        };
        div()
            .flex_1()
            .min_w_0()
            .relative()
            .h(px(m.settings_control_height))
            .px(px(m.filter_menu_field_pad_x))
            .flex()
            .items_center()
            .rounded(px(m.input_radius))
            .bg(theme.input_bg)
            .border(px(m.control_border))
            .border_color(border)
            .when(focused, |d| {
                d.child(dialog::focus_ring(
                    px(m.control_border),
                    m.focus_outline,
                    m.input_radius,
                    outline,
                ))
            })
            .child(focus_cycle::reveal_with_margin(
                &handle,
                px(layout.field_margin),
            ))
            .child(div().flex_1().min_w_0().h_full().child(input))
            .into_any_element()
    }

    /// A button of the form's own.
    fn button(
        &mut self,
        name: &'static str,
        label: &'static str,
        kind: ButtonKind,
        press: fn(&mut ConnectionForm, &mut Context<ConnectionForm>),
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let handle = self.stop_handle(name, cx);
        let focused = handle.is_focused(window);
        let (click, key) = (cx.entity(), cx.entity());
        let b = if tui {
            dialog::tui_button(
                ElementId::Name(name.into()),
                label,
                kind,
                focused,
                &theme,
                cell,
            )
        } else {
            dialog::button_frame(name, kind, focused, &theme, &m)
                .h(gpui::auto())
                .min_h(px(m.button_height))
                .max_w_full()
                .child(wrapped(label, None))
        };
        focus_cycle::stop_with_margin(
            b.on_click(move |_, _, cx| click.update(cx, press)),
            &handle,
            px(if tui { 0. } else { m.focus_outline }),
            move |_, cx| key.update(cx, press),
        )
        .into_any_element()
    }

    /// A field with the browse button after it.
    fn file_row(
        &mut self,
        layout: &FormLayout,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let field = self.field(Input::File, layout, window, cx);
        let handle = self.stop_handle("form-browse", cx);
        let focused = handle.is_focused(window);
        let (click, key) = (cx.entity(), cx.entity());
        let browse = if tui {
            dialog::tui_button(
                "form-browse",
                "…",
                ButtonKind::Secondary,
                focused,
                &theme,
                cell,
            )
        } else {
            let d = div()
                .id("form-browse")
                .size(px(m.settings_control_height))
                .flex_shrink_0()
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(m.button_radius))
                .cursor_pointer()
                .hover(|s| s.bg(theme.ghost_hovered))
                .tooltip(crate::tooltip::Tooltip::text("Choose a file"))
                .child(icon("weep/folder-outline", m.icon_size, theme.icon_primary));
            focus_cycle::ring(d.relative(), focused, m.button_radius, &theme, &m)
        };
        let browse = focus_cycle::stop_with_margin(
            browse.on_click(move |_, _, cx| click.update(cx, |this, cx| this.browse(cx))),
            &handle,
            px(if tui { 0. } else { m.focus_outline }),
            move |_, cx| key.update(cx, |this, cx| this.browse(cx)),
        );
        let gap = if tui {
            cell.w
        } else {
            m.settings_scope_chip_gap
        };
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .items_center()
            .gap(px(gap))
            .child(field)
            .child(browse)
            .into_any_element()
    }
}

/// The chips' names, per group (their focus handles' keys).
static DRIVER_CHIPS: [&str; 8] = [
    "form-driver-0",
    "form-driver-1",
    "form-driver-2",
    "form-driver-3",
    "form-driver-4",
    "form-driver-5",
    "form-driver-6",
    "form-driver-7",
];
static BY_CHIPS: [&str; 2] = ["form-by-fields", "form-by-url"];
static AUTH_CHIPS: [&str; 3] = ["form-auth-password", "form-auth-none", "form-auth-pgpass"];
static SAVE_CHIPS: [&str; 3] = ["form-save-forever", "form-save-restart", "form-save-never"];
static TX_CHIPS: [&str; 2] = ["form-tx-auto", "form-tx-manual"];
static PLACE_CHIPS: [&str; 2] = ["form-place-workspace", "form-place-user"];
static SSL_CHIPS: [&str; 6] = [
    "form-ssl-0",
    "form-ssl-1",
    "form-ssl-2",
    "form-ssl-3",
    "form-ssl-4",
    "form-ssl-5",
];
static SSH_AUTH_CHIPS: [&str; 3] = ["form-ssh-agent", "form-ssh-key", "form-ssh-password"];

/// The SSH authentication's chips.
pub const SSH_AUTH_LABELS: [&str; 3] = ["Agent and config", "Key file", "Password"];

fn auth_at(ix: usize) -> Auth {
    [Auth::Password, Auth::None, Auth::Pgpass][ix.min(2)]
}

fn save_at(ix: usize) -> SavePassword {
    [
        SavePassword::Forever,
        SavePassword::UntilRestart,
        SavePassword::Never,
    ][ix.min(2)]
}

struct FormLayout {
    stacked: bool,
    inset: f32,
    top: f32,
    field_margin: f32,
}

impl FormLayout {
    fn fit(width: f32, height: f32, m: &Metrics) -> Self {
        let stacked = width < LABEL_WIDTH * m.zoom + m.settings_control_width + 2. * m.dialog_pad;
        let inset = if stacked {
            m.settings_card_pad
        } else {
            m.dialog_pad
        };
        let short = height
            < m.settings_field_top + m.dialog_title_line + m.dialog_title_gap + 2. * m.settings_row;
        let top = if short {
            m.settings_card_pad
        } else {
            m.settings_field_top
        };
        let ring = m.control_border + m.focus_outline;
        let margin = if stacked {
            m.settings_label_line + m.settings_scope_chip_gap + ring
        } else {
            ring
        };
        // reveal_shift aligns a tall target at the top. Keep the label above
        // the field before spending any spare room below the focus ring.
        let field_margin = margin.min((height - m.settings_control_height - ring).max(0.));
        Self {
            stacked,
            inset,
            top,
            field_margin,
        }
    }

    /// A labelled row.
    fn row(&self, label: &'static str, control: AnyElement, cx: &App) -> AnyElement {
        let theme = cx.global::<Theme>();
        let m = cx.global::<Metrics>();
        if Skin::current(cx) == Skin::Tui {
            let cell = Cell::current(cx);
            return div()
                .min_h(px(cell.h))
                .flex()
                .child(
                    div()
                        .w(cell.cols(LABEL_COLS))
                        .flex_shrink_0()
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(skin::fit_text(label, LABEL_COLS - 1))),
                )
                .child(div().flex_1().min_w_0().child(control))
                .into_any_element();
        }
        let row = div().flex().flex_shrink_0().min_w_0();
        let caption = wrapped(label, None)
            .text_color(theme.text_secondary)
            .line_height(px(m.settings_label_line));
        let content = div().flex().items_center().min_w_0().child(control);
        if self.stacked {
            row.flex_col()
                .mb(px(m.settings_label_gap))
                .gap(px(m.settings_scope_chip_gap))
                .when(!label.is_empty(), |d| d.child(caption))
                .child(content.w_full())
        } else {
            row.min_h(px(m.settings_row))
                .items_center()
                .child(
                    caption
                        .w(px(LABEL_WIDTH * m.zoom))
                        .flex_shrink_0()
                        .pr(px(m.settings_label_gap)),
                )
                .child(content.flex_1())
        }
        .into_any_element()
    }
}

impl Render for ConnectionForm {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if Skin::current(cx) == Skin::Tui {
            return self.render_form(Size::default(), window, cx);
        }
        let theme = cx.global::<Theme>();
        let m = cx.global::<Metrics>();
        let messages = self.messages(theme);
        let form = cx.entity();
        let body = gpui::container_query(move |size, window, cx| {
            form.update(cx, |this, cx| this.render_form(size, window, cx))
        });
        div()
            .size_full()
            .flex()
            .flex_col()
            .child(
                div()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .child(body.size_full())
                    .child(crate::scrollbar::scrollbar(
                        "connection-form-scroll",
                        &self.scroll,
                        m.scrollbar_thumb,
                        theme,
                        m,
                    )),
            )
            .when(!messages.is_empty(), |d| {
                d.child(
                    div()
                        .id("connection-result")
                        .flex_shrink_0()
                        .max_h(gpui::relative(0.5))
                        .overflow_y_scroll()
                        .bg(theme.background_secondary)
                        .rounded_b(px(m.island_radius))
                        .map(|d| theme.panel_text(d, None))
                        .line_height(px(m.settings_label_line))
                        .px(px(m.settings_card_pad))
                        .child(
                            div()
                                .w(px(FORM_WIDTH * m.zoom))
                                .max_w_full()
                                .mx_auto()
                                .py(px(m.settings_scope_chip_gap))
                                .children(messages),
                        ),
                )
            })
            .into_any_element()
    }
}

impl ConnectionForm {
    fn messages(&self, theme: &Theme) -> Vec<gpui::Div> {
        // What is wrong, then what was done.
        let mut lines: Vec<(String, gpui::Hsla)> = self
            .problems
            .iter()
            .map(|p| (p.text.clone(), theme.text_dangerous))
            .collect();
        if self.gone {
            lines.push((
                "This connection is no longer in its file: Save adds it again".to_string(),
                theme.text_secondary,
            ));
        }
        match &self.said {
            Some(Said::Testing) => lines.push(("Connecting…".into(), theme.text_secondary)),
            Some(Said::Tested(result)) => lines.push((
                tested_text(result),
                if result.is_ok() {
                    theme.text_secondary
                } else {
                    theme.text_dangerous
                },
            )),
            Some(Said::Saved(text)) => lines.push((text.clone(), theme.text_secondary)),
            Some(Said::Error(text)) => lines.push((text.clone(), theme.text_dangerous)),
            None => {}
        }
        lines
            .into_iter()
            .map(|(text, color)| wrapped(SharedString::from(text), None).text_color(color))
            .collect()
    }

    fn render_form(
        &mut self,
        size: Size<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let tui = Skin::current(cx) == Skin::Tui;
        let theme = cx.global::<Theme>().clone();
        let m = *cx.global::<Metrics>();
        let cell = Cell::current(cx);
        let layout = FormLayout::fit(size.width.into(), size.height.into(), &m);
        self.order.clear();
        let draft = self.draft.clone();
        let mut rows: Vec<AnyElement> = Vec::new();

        let title = match (&self.editing, self.gone) {
            (None, _) => "New Connection".to_string(),
            (Some(_), false) => format!("Connection {}", self.title()),
            (Some(_), true) => format!("Connection {} (gone from its file)", self.title()),
        };
        rows.push(if tui {
            div()
                .h(px(cell.h))
                .text_color(theme.text_primary)
                .child(SharedString::from(title))
                .into_any_element()
        } else {
            wrapped(SharedString::from(title), None)
                .line_height(px(m.dialog_title_line))
                .mb(px(m.dialog_title_gap))
                .text_size(px(m.dialog_title_font))
                .text_color(theme.text_primary)
                .into_any_element()
        });

        let name = self.field(Input::Name, &layout, window, cx);
        rows.push(layout.row("Name", name, cx));

        let labels: Vec<String> = DRIVERS
            .iter()
            .map(|row| Driver::from(row.id.to_string()).name().to_string())
            .collect();
        let on = DRIVERS
            .iter()
            .position(|row| row.id == draft.driver.id())
            .unwrap_or(usize::MAX);
        let drivers = self.chips(
            &DRIVER_CHIPS[..DRIVERS.len().min(DRIVER_CHIPS.len())],
            labels,
            on,
            |d, ix| d.set_driver(Driver::from(DRIVERS[ix].id.to_string())),
            window,
            cx,
        );
        rows.push(layout.row("Driver", drivers, cx));

        let by = self.chips(
            &BY_CHIPS,
            vec!["Fields".into(), "URL".into()],
            usize::from(draft.by_url),
            |d, ix| d.set_by_url(ix == 1),
            window,
            cx,
        );
        rows.push(layout.row("Connect by", by, cx));

        let file = draft.is_file();
        if draft.by_url {
            let url = self.field(Input::Url, &layout, window, cx);
            rows.push(layout.row("URL", url, cx));
        } else if file {
            if !draft.memory {
                let file_row = self.file_row(&layout, window, cx);
                rows.push(layout.row("File", file_row, cx));
            }
            let memory = self.check(
                "form-memory",
                "In memory",
                draft.memory,
                |d| {
                    d.memory = !d.memory;
                    d.fields_changed();
                },
                window,
                cx,
            );
            rows.push(layout.row(if draft.memory { "File" } else { "" }, memory, cx));
        } else {
            for (which, label) in [
                (Input::Host, "Host"),
                (Input::Port, "Port"),
                (Input::Database, "Database"),
            ] {
                let field = self.field(which, &layout, window, cx);
                rows.push(layout.row(label, field, cx));
            }
        }
        if !file {
            let user = self.field(Input::User, &layout, window, cx);
            rows.push(layout.row("User", user, cx));
            let pgpass = draft.row().is_some_and(|row| row.pgpass);
            let mut labels = vec!["Password".to_string(), "None".to_string()];
            if pgpass {
                labels.push("~/.pgpass".to_string());
            }
            let count = labels.len();
            let on = match draft.auth {
                Auth::Password => 0,
                Auth::None => 1,
                Auth::Pgpass => 2,
            };
            let auth = self.chips(
                &AUTH_CHIPS[..count],
                labels,
                on,
                |d, ix| d.auth = auth_at(ix),
                window,
                cx,
            );
            rows.push(layout.row("Authentication", auth, cx));
            if draft.auth == Auth::Password {
                let password = self.field(Input::Password, &layout, window, cx);
                rows.push(layout.row("Password", password, cx));
                let on = match draft.save_password {
                    SavePassword::Forever => 0,
                    SavePassword::UntilRestart => 1,
                    SavePassword::Never => 2,
                };
                let save = self.chips(
                    &SAVE_CHIPS,
                    vec![
                        "In the keyring".into(),
                        "Until WEEP quits".into(),
                        "Ask each time".into(),
                    ],
                    on,
                    |d, ix| d.save_password = save_at(ix),
                    window,
                    cx,
                );
                rows.push(layout.row("Keep the password", save, cx));
            }

            // Encryption, in the words of the driver's own client.
            let modes = SslMode::of(&draft.driver);
            let labels: Vec<String> = modes
                .iter()
                .map(|mode| mode.word(&draft.driver).to_string())
                .collect();
            let on = modes
                .iter()
                .position(|mode| *mode == draft.ssl_mode)
                .unwrap_or(usize::MAX);
            let ssl = self.chips(
                &SSL_CHIPS[..modes.len()],
                labels,
                on,
                |d, ix| {
                    if let Some(mode) = SslMode::of(&d.driver).get(ix) {
                        d.ssl_mode = *mode;
                    }
                },
                window,
                cx,
            );
            rows.push(layout.row("Encryption", ssl, cx));
            if draft.ssl_mode != SslMode::Disable
                || !draft.ssl_cert.is_empty()
                || !draft.ssl_key.is_empty()
                || [Input::SslCert, Input::SslKey]
                    .iter()
                    .any(|i| self.inputs[i].read(cx).focus_handle(cx).is_focused(window))
            {
                for (which, label) in [
                    (Input::SslCa, "CA file"),
                    (Input::SslCert, "Client certificate"),
                    (Input::SslKey, "Client key"),
                ] {
                    let field = self.field(which, &layout, window, cx);
                    rows.push(layout.row(label, field, cx));
                }
            }

            // The SSH tunnel.
            let ssh = self.check(
                "form-ssh",
                "Through an SSH tunnel",
                draft.ssh,
                |d| d.ssh = !d.ssh,
                window,
                cx,
            );
            rows.push(layout.row("SSH", ssh, cx));
            if draft.ssh {
                for (which, label) in [
                    (Input::SshHost, "SSH host"),
                    (Input::SshPort, "SSH port"),
                    (Input::SshUser, "SSH user"),
                ] {
                    let field = self.field(which, &layout, window, cx);
                    rows.push(layout.row(label, field, cx));
                }
                let on = SshAuth::ALL
                    .iter()
                    .position(|auth| *auth == draft.ssh_auth)
                    .unwrap_or(0);
                let auth = self.chips(
                    &SSH_AUTH_CHIPS,
                    SSH_AUTH_LABELS
                        .iter()
                        .map(|label| label.to_string())
                        .collect(),
                    on,
                    |d, ix| d.ssh_auth = SshAuth::ALL[ix.min(2)],
                    window,
                    cx,
                );
                rows.push(layout.row("SSH authentication", auth, cx));
                if draft.ssh_auth == SshAuth::Key {
                    let key = self.field(Input::SshKey, &layout, window, cx);
                    rows.push(layout.row("SSH key file", key, cx));
                }
                let local = self.field(Input::SshLocalPort, &layout, window, cx);
                rows.push(layout.row("Local port", local, cx));
            }
        }

        let tx = self.chips(
            &TX_CHIPS,
            vec!["Auto-commit".into(), "Manual".into()],
            usize::from(draft.transactions == Transactions::Manual),
            |d, ix| {
                d.transactions = if ix == 1 {
                    Transactions::Manual
                } else {
                    Transactions::Auto
                }
            },
            window,
            cx,
        );
        rows.push(layout.row("Transactions", tx, cx));
        let read_only = self.check(
            "form-read-only",
            "Read-only",
            draft.read_only,
            |d| d.read_only = !d.read_only,
            window,
            cx,
        );
        rows.push(layout.row("", read_only, cx));
        let idle = self.field(Input::AutoDisconnect, &layout, window, cx);
        rows.push(layout.row("Disconnect when idle (s)", idle, cx));
        let place = self.chips(
            &PLACE_CHIPS,
            vec!["This workspace".into(), "Every workspace".into()],
            usize::from(draft.place == Place::User),
            |d, ix| {
                d.place = if ix == 1 {
                    Place::User
                } else {
                    Place::Workspace
                }
            },
            window,
            cx,
        );
        rows.push(layout.row("Kept for", place, cx));

        let save = self.button(
            "form-save",
            "Save",
            ButtonKind::Primary,
            Self::save,
            window,
            cx,
        );
        let test = self.button(
            "form-test",
            "Test Connection",
            ButtonKind::Secondary,
            Self::test,
            window,
            cx,
        );
        let delete = self.editing.is_some().then(|| {
            self.button(
                "form-delete",
                "Delete",
                ButtonKind::Dangerous,
                Self::delete,
                window,
                cx,
            )
        });
        let gap = if tui { cell.w } else { m.dialog_button_gap };
        let buttons = div()
            .mt(if tui {
                px(cell.h)
            } else {
                px(m.dialog_title_gap)
            })
            .flex()
            .items_center()
            .when(!tui, |d| d.flex_wrap())
            .gap(px(gap))
            .child(save)
            .child(test)
            .child(div().flex_1())
            .children(delete);
        let column = div()
            .flex()
            .flex_col()
            .children(rows)
            .child(buttons)
            .when(tui, |d| d.children(self.messages(&theme)));
        let column = if tui {
            column
                .w(cell.cols(LABEL_COLS + FIELD_COLS + 4))
                .max_w_full()
                .pl(px(cell.w))
                .pt(px(cell.h))
        } else {
            column
                .w(px(FORM_WIDTH * m.zoom))
                .max_w_full()
                .mx_auto()
                .py(px(layout.top))
        };
        if !tui && self.scroll.bounds().size != size {
            if let Some(active) = self.order.iter().find(|h| h.is_focused(window)) {
                focus_cycle::request_reveal(active);
            }
        }
        div()
            .id("connection-form")
            .when(!tui, |d| d.px(px(layout.inset)))
            .key_context("ConnectionForm")
            .track_focus(&self.focus_handle)
            .on_action(cx.listener(|form, _: &crate::actions::Save, _, cx| form.save(cx)))
            .on_action(cx.listener(Self::focus_next))
            .on_action(cx.listener(Self::focus_prev))
            .size_full()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .map(|d| theme.panel_text(d, tui.then_some(cell)))
            .when(tui, |d| d.line_height(px(cell.h)))
            .text_color(theme.text_primary)
            .child(focus_cycle::scrolls(&self.scroll))
            .child(column)
            .child(focus_cycle::scrolls_end())
            .into_any_element()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use weep_db::form::Shape;

    #[test]
    fn narrow_connection_panes_keep_the_whole_name_field() {
        let m = Metrics::at(1.55);
        let layout = FormLayout::fit(301., 150., &m);
        assert!(layout.stacked);
        assert!(301. - 2. * layout.inset > LABEL_WIDTH * m.zoom);
        let bottom = layout.top
            + m.dialog_title_line
            + m.dialog_title_gap
            + m.settings_label_line
            + m.settings_scope_chip_gap
            + m.settings_control_height
            + m.focus_outline
            + m.control_border;
        assert!(bottom <= 150.);
        assert!(layout.field_margin >= m.settings_label_line + m.settings_scope_chip_gap);
    }

    #[test]
    fn form_switches_columns_at_the_control_width_and_bounds_the_focus_margin() {
        for zoom in [0.8, 1., 1.2, 1.55, 1.7, 2.] {
            let m = Metrics::at(zoom);
            let wide = FORM_WIDTH * zoom + 2. * m.dialog_pad;
            let fit = FormLayout::fit(wide, 700. * zoom, &m);
            assert!(!fit.stacked);
            assert_eq!(fit.inset, m.dialog_pad);
            assert_eq!(fit.top, m.settings_field_top);
            for h in [0., m.settings_control_height, 52. * zoom, 88. * zoom] {
                let narrow = FormLayout::fit(260. * zoom, h, &m);
                assert!(narrow.stacked);
                assert!(narrow.field_margin >= 0.);
                let ring = m.focus_outline + m.control_border;
                let input = m.settings_control_height + ring;
                assert!(narrow.field_margin + input <= h.max(input) + 0.01);
            }
        }
    }

    #[test]
    fn the_label_and_input_stay_together_above_a_two_line_reply() {
        let m = Metrics::at(1.55);
        let height = 150. - 2. * (m.settings_label_line + m.settings_scope_chip_gap);
        let margin = FormLayout::fit(301., height, &m).field_margin;
        let shift = focus_cycle::reveal_shift(
            200. - margin,
            200. + m.settings_control_height + margin,
            0.,
            height,
        );
        let y = 200. + shift;
        assert!(y >= m.settings_label_line + m.settings_scope_chip_gap);
        assert!(y + m.settings_control_height + m.focus_outline <= height);
    }

    #[test]
    fn a_failed_submit_targets_the_input_that_needs_correction() {
        let mut draft = Draft::new(Driver::Sqlite, Place::Workspace);
        let input = |d: &Draft| Input::correction(d.check()[0].field, d);
        assert_eq!(input(&draft), Some(Input::File));

        draft.set_driver(Driver::Postgresql);
        draft.port = "65536".into();
        assert_eq!(input(&draft), Some(Input::Port));
        draft.port.clear();
        draft.ssl_cert = "client.pem".into();
        assert_eq!(input(&draft), Some(Input::SslKey));
        draft.ssl_cert.clear();
        draft.ssl_key = "private.pem".into();
        assert_eq!(input(&draft), Some(Input::SslCert));
    }

    #[test]
    fn test_connection_says_what_answered() {
        let server = ServerInfo {
            product: "PostgreSQL".into(),
            version: "17.2".into(),
            ..ServerInfo::default()
        };
        assert!(server_reply(&server, Duration::from_micros(20)).ends_with("<0.1 ms"));
        assert_eq!(
            tested_text(&Ok((server, Duration::from_micros(1500)))),
            "Connected: PostgreSQL 17.2, answered in 1.5 ms"
        );
        assert_eq!(
            tested_text(&Err("[28P01] password authentication failed".into())),
            "Cannot connect: [28P01] password authentication failed"
        );
    }

    #[test]
    fn every_driver_row_has_a_chip() {
        assert!(DRIVERS.len() <= DRIVER_CHIPS.len());
        assert_eq!(auth_at(2), Auth::Pgpass);
        assert_eq!(save_at(1), SavePassword::UntilRestart);
        for place in [Place::Workspace, Place::User] {
            assert_eq!(place_of(scope_of(place)), place);
        }
    }

    #[test]
    fn a_shape_is_a_drivers_own() {
        for row in DRIVERS {
            let driver = Driver::from(row.id.to_string());
            assert_eq!(row.shape == Shape::File, driver.is_file());
        }
    }
}
