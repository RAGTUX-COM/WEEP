//! The databases pack's step 14: the MCP server for agents
//! (`weep-mcp`, `docs/databases.md`, "Step 14").
//!
//! - **One server a WEEP process**, started when the user's own
//!   `weep.database.mcp.enabled` turns on (off by default; a workspace's
//!   settings file cannot turn it on or loosen a permission: only the user's
//!   file is read) and stopped when it turns off. It listens on 127.0.0.1 at
//!   a port the system picks, with a bearer token made at its start.
//! - **A path a workspace**: each workspace registers itself and gets a
//!   random key; a terminal the workspace opens has `WEEP_MCP_URL` (the
//!   server's address with that path) and `WEEP_MCP_TOKEN`, so an agent
//!   started there reaches this workspace's connections, the user's config
//!   folder's included, and no other workspace's. A terminal opened before
//!   the server started has neither.
//! - **The tools run through the workspace's store** (`database_store.rs`):
//!   [`AppHost`] hands each call from the server's thread to the main
//!   thread and waits for the store's answer. A statement runs on the
//!   connection's one session, in its transaction mode; a connect asks for a
//!   password in the store's own dialog.
//! - **Asked** calls show here as a card over the window with the tool, the
//!   connection and the exact SQL, and Allow and Deny; no answer within the
//!   server's time denies it. Not a modal dialog: the window goes on as ever.
//! - `weep/database/mcp/write-config` writes the workspace's `.mcp.json`
//!   with the server's entry, which names the two variables, never their
//!   values.

use super::*;
use crate::database_store::{
    ConnectionId, ConnectionState, ImportEvent, RequestId, Scope, StoreEvent,
};
use crate::dialog::ButtonKind;
use crate::skin::{self, Skin};
use futures::channel::mpsc::{unbounded, UnboundedReceiver, UnboundedSender};
use futures::StreamExt;
use gpui::{AnyElement, App, Global, SharedString};
use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::Weak;
use weep_db::{Catalog, Outcome, ResultSet};
use weep_mcp::host::{agent_id, target_words, USER_PREFIX};
use weep_mcp::{Answer, Ask, Category, ConnectionSummary, Host, Permissions, Server, Tested};

/// How long a call waits for the store: a connect may wait for the user's
/// password, and a statement may run long (estimate).
const STORE_WAIT: Duration = Duration::from_secs(600);
/// How long a call that only reads the store's state waits.
const QUICK_WAIT: Duration = Duration::from_secs(10);
/// The most lines of SQL a prompt shows before it scrolls (the Fleet skin)
/// or is cut (the tui skin). Estimate.
const PROMPT_SQL_LINES: usize = 12;

/// The process's one server, while `weep.database.mcp.enabled` is on.
#[derive(Default)]
pub(crate) struct McpServer {
    server: Option<Arc<Server>>,
}

impl Global for McpServer {}

/// What a call asks of the main thread, with where its answer goes.
enum Job {
    Connections(Sender<Vec<ConnectionSummary>>),
    Test(String, Sender<Result<Tested, String>>),
    Catalog(String, Option<String>, Sender<Result<Catalog, String>>),
    Run {
        id: String,
        key: u64,
        sql: String,
        limit: usize,
        reply: Sender<Result<Outcome, weep_db::Error>>,
    },
    Fetch {
        id: String,
        key: u64,
        from: usize,
        limit: usize,
        reply: Sender<Result<ResultSet, weep_db::Error>>,
    },
    Cancel(String, Sender<bool>),
    Discard(String, u64),
    Ask(Ask, Duration, Sender<Answer>),
    Written(String),
    History(
        String,
        weep_db::history::Query,
        Sender<Result<Vec<weep_db::history::Record>, String>>,
    ),
    Import(
        String,
        weep_db::import::Job,
        Sender<Result<weep_db::import::Imported, String>>,
    ),
}

/// The server's way into a workspace: a channel to its main thread.
struct AppHost {
    root: PathBuf,
    jobs: UnboundedSender<Job>,
}

impl AppHost {
    /// Hands a job to the main thread and waits for its answer.
    fn wait<T>(&self, make: impl FnOnce(Sender<T>) -> Job, wait: Duration) -> Option<T> {
        let (tx, rx) = channel();
        self.jobs.unbounded_send(make(tx)).ok()?;
        rx.recv_timeout(wait).ok()
    }
}

const GONE: &str = "the WEEP workspace did not answer (closed, or still waiting)";

impl Host for AppHost {
    fn root(&self) -> PathBuf {
        self.root.clone()
    }

    fn connections(&self) -> Vec<ConnectionSummary> {
        self.wait(Job::Connections, QUICK_WAIT).unwrap_or_default()
    }

    fn test(&self, id: &str) -> Result<Tested, String> {
        self.wait(|tx| Job::Test(id.to_string(), tx), STORE_WAIT)
            .unwrap_or_else(|| Err(GONE.to_string()))
    }

    fn catalog(&self, id: &str, schema: Option<&str>) -> Result<Catalog, String> {
        self.wait(
            |tx| Job::Catalog(id.to_string(), schema.map(str::to_string), tx),
            STORE_WAIT,
        )
        .unwrap_or_else(|| Err(GONE.to_string()))
    }

    fn run(&self, id: &str, key: u64, sql: &str, limit: usize) -> Result<Outcome, weep_db::Error> {
        self.wait(
            |reply| Job::Run {
                id: id.to_string(),
                key,
                sql: sql.to_string(),
                limit,
                reply,
            },
            STORE_WAIT,
        )
        .unwrap_or_else(|| Err(weep_db::Error::new(GONE)))
    }

    fn fetch(
        &self,
        id: &str,
        key: u64,
        from: usize,
        limit: usize,
    ) -> Result<ResultSet, weep_db::Error> {
        self.wait(
            |reply| Job::Fetch {
                id: id.to_string(),
                key,
                from,
                limit,
                reply,
            },
            STORE_WAIT,
        )
        .unwrap_or_else(|| Err(weep_db::Error::new(GONE)))
    }

    fn cancel(&self, id: &str) -> bool {
        self.wait(|tx| Job::Cancel(id.to_string(), tx), QUICK_WAIT)
            .unwrap_or(false)
    }

    fn discard(&self, id: &str, key: u64) {
        let _ = self.jobs.unbounded_send(Job::Discard(id.to_string(), key));
    }

    fn ask(&self, ask: &Ask, timeout: Duration) -> Answer {
        // The card goes by itself at `timeout`; a little more here for the
        // main thread to say so.
        self.wait(
            |tx| Job::Ask(ask.clone(), timeout, tx),
            timeout + Duration::from_secs(5),
        )
        .unwrap_or(Answer::NoAnswer)
    }

    fn connections_written(&self, note: &str) {
        let _ = self.jobs.unbounded_send(Job::Written(note.to_string()));
    }

    fn history(
        &self,
        id: &str,
        query: &weep_db::history::Query,
    ) -> Result<Vec<weep_db::history::Record>, String> {
        self.wait(
            |tx| Job::History(id.to_string(), query.clone(), tx),
            QUICK_WAIT,
        )
        .unwrap_or_else(|| Err(GONE.to_string()))
    }

    fn import(
        &self,
        id: &str,
        job: weep_db::import::Job,
    ) -> Result<weep_db::import::Imported, String> {
        self.wait(|tx| Job::Import(id.to_string(), job, tx), STORE_WAIT)
            .unwrap_or_else(|| Err(GONE.to_string()))
    }
}

/// A catalog asked for, waiting on the store.
struct CatalogWait {
    id: ConnectionId,
    schema: Option<String>,
    connect_asked: bool,
    read_asked: bool,
    reply: Sender<Result<Catalog, String>>,
}

/// An import whose connection is not open yet: the schema it was planned on
/// may come from the catalog kept on the disk, which opens nothing.
struct ImportWait {
    id: ConnectionId,
    job: weep_db::import::Job,
    connect_asked: bool,
    reply: Sender<Result<weep_db::import::Imported, String>>,
}

/// What an [`ImportWait`] does next, by its connection's state.
#[derive(Debug, PartialEq, Eq)]
enum ImportStep {
    Start,
    Connect,
    Wait,
    Refuse(String),
}

fn import_step(state: &ConnectionState, connect_asked: bool) -> ImportStep {
    match state {
        ConnectionState::Connected => ImportStep::Start,
        ConnectionState::Connecting => ImportStep::Wait,
        ConnectionState::Failed(words) if connect_asked => ImportStep::Refuse(words.clone()),
        ConnectionState::Disconnected if connect_asked => {
            ImportStep::Refuse("the connection did not open".into())
        }
        ConnectionState::Disconnected | ConnectionState::Failed(_) => ImportStep::Connect,
    }
}

/// An asked call on the screen.
pub(super) struct AgentAsk {
    id: u64,
    ask: Ask,
    reply: Sender<Answer>,
}

/// The workspace's part: its registration, the calls waiting on the store,
/// the asked calls showing.
pub(super) struct McpState {
    registered: Option<(Weak<Server>, String)>,
    jobs: UnboundedSender<Job>,
    incoming: Option<UnboundedReceiver<Job>>,
    runs: HashMap<RequestId, Sender<Result<Outcome, weep_db::Error>>>,
    fetches: HashMap<RequestId, Sender<Result<ResultSet, weep_db::Error>>>,
    tests: Vec<(ConnectionId, Sender<Result<Tested, String>>)>,
    catalogs: Vec<CatalogWait>,
    import_waits: Vec<ImportWait>,
    /// An agent's imports running, with the table's name for the words.
    imports: HashMap<RequestId, (String, Sender<Result<weep_db::import::Imported, String>>)>,
    asks: Vec<AgentAsk>,
    next_ask: u64,
}

impl McpState {
    pub(super) fn new() -> McpState {
        let (jobs, incoming) = unbounded();
        McpState {
            registered: None,
            jobs,
            incoming: Some(incoming),
            runs: HashMap::new(),
            fetches: HashMap::new(),
            tests: Vec::new(),
            catalogs: Vec::new(),
            import_waits: Vec::new(),
            imports: HashMap::new(),
            asks: Vec::new(),
            next_ask: 0,
        }
    }

    fn unregister(&mut self) {
        if let Some((server, key)) = self.registered.take() {
            if let Some(server) = server.upgrade() {
                server.unregister(&key);
            }
        }
    }
}

impl Drop for McpState {
    /// A closed workspace's path answers no more.
    fn drop(&mut self) {
        self.unregister();
    }
}

/// The user's settings only: `AppSettings.settings` is the user's file
/// over Fleet's, never a workspace's.
fn user_permissions(cx: &App) -> Permissions {
    let settings = &cx.global::<AppSettings>().settings;
    Permissions::from_settings(|key| settings.str(key))
}

fn enabled(cx: &App) -> bool {
    cx.global::<AppSettings>()
        .settings
        .bool(weep_mcp::ENABLED)
        .unwrap_or(false)
}

/// The server as the settings want it: started, given the permissions,
/// or stopped. The error of a start that failed, and whether this call
/// started it.
fn sync_server(cx: &mut App) -> (Option<Arc<Server>>, Option<String>, bool) {
    let current = cx.try_global::<McpServer>().and_then(|g| g.server.clone());
    let permissions = user_permissions(cx);
    match (enabled(cx), current) {
        (true, Some(server)) => {
            server.set_permissions(permissions);
            (Some(server), None, false)
        }
        (true, None) => match Server::start(permissions) {
            Ok(server) => {
                let server = Arc::new(server);
                cx.set_global(McpServer {
                    server: Some(server.clone()),
                });
                (Some(server), None, true)
            }
            Err(e) => (None, Some(e.to_string()), false),
        },
        (false, Some(_)) => {
            cx.set_global(McpServer { server: None });
            (None, None, false)
        }
        (false, None) => (None, None, false),
    }
}

/// What the database said it is, and while connected how the connection
/// reaches it: `PostgreSQL 17.2 (TLS 1.3, SSH bastion)`.
fn server_words(server: &weep_db::ServerInfo, connected: bool) -> String {
    let what = format!("{} {}", server.product, server.version);
    match server.link().filter(|_| connected) {
        Some(link) => format!("{what} ({link})"),
        None => what,
    }
}

/// The id of the store's connection an agent names.
fn connection_id(agent: &str) -> ConnectionId {
    match agent.strip_prefix(USER_PREFIX) {
        Some(key) => ConnectionId {
            scope: Scope::User,
            key: key.to_string(),
        },
        None => ConnectionId {
            scope: Scope::Workspace,
            key: agent.to_string(),
        },
    }
}

/// A state in the words the tools give.
fn state_words(state: &ConnectionState) -> String {
    match state {
        ConnectionState::Disconnected => "disconnected".into(),
        ConnectionState::Connecting => "connecting".into(),
        ConnectionState::Connected => "connected".into(),
        ConnectionState::Failed(words) => format!("failed: {words}"),
    }
}

/// The categories in a prompt's words: "read data and change data".
pub(super) fn categories_words(categories: &[Category]) -> String {
    let words: Vec<&str> = categories.iter().map(|c| c.words()).collect();
    match words.as_slice() {
        [] => String::new(),
        [one] => one.to_string(),
        [rest @ .., last] => format!("{} and {last}", rest.join(", ")),
    }
}

/// A prompt's second line: the tool, the connection and what it needs.
pub(super) fn ask_line(ask: &Ask) -> String {
    format!(
        "{} on {}: needs to {}",
        ask.tool,
        ask.connection,
        categories_words(&ask.categories)
    )
}

pub(super) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::database_mcp_write_config))
}

impl Workspace {
    pub(super) fn init_mcp(&mut self, cx: &mut Context<Self>) {
        if let Some(mut incoming) = self.mcp.incoming.take() {
            cx.spawn(async move |this, cx| {
                while let Some(job) = incoming.next().await {
                    if this.update(cx, |this, cx| this.mcp_job(job, cx)).is_err() {
                        break;
                    }
                }
            })
            .detach();
        }
        let store = self.databases.store.clone();
        cx.subscribe(&store, |this, _, event: &StoreEvent, cx| {
            this.on_mcp_store_event(event, cx)
        })
        .detach();
        cx.subscribe(&store, |this, _, event: &ImportEvent, cx| {
            this.on_mcp_import_event(event, cx)
        })
        .detach();
        cx.observe_global::<AppSettings>(|this, cx| this.mcp_sync(cx))
            .detach();
        self.mcp_sync(cx);
    }

    /// The server started, stopped or given new permissions: this
    /// workspace registered with the one running.
    fn mcp_sync(&mut self, cx: &mut Context<Self>) {
        let (server, error, started) = sync_server(cx);
        if let Some(error) = error {
            self.notify_error("The database server for agents did not start", error, cx);
        }
        let same = match (&self.mcp.registered, &server) {
            (Some((weak, _)), Some(server)) => weak
                .upgrade()
                .is_some_and(|held| Arc::ptr_eq(&held, server)),
            (None, None) => true,
            _ => false,
        };
        if same {
            return;
        }
        self.mcp.unregister();
        // Asked calls of a server gone are answered no.
        for ask in self.mcp.asks.drain(..) {
            let _ = ask.reply.send(Answer::Deny);
        }
        let Some(server) = server else {
            cx.notify();
            return;
        };
        let host = Arc::new(AppHost {
            root: self.root.clone(),
            jobs: self.mcp.jobs.clone(),
        });
        match server.register(host) {
            Ok(key) => {
                self.mcp.registered = Some((Arc::downgrade(&server), key));
                if started {
                    self.notify(
                        Level::Info,
                        "The database server for agents is on",
                        Some(
                            "An agent started in a new terminal of WEEP reaches this workspace's connections through WEEP_MCP_URL and WEEP_MCP_TOKEN. Each call is allowed, asked or denied by the weep.database.mcp.permissions settings"
                                .to_string(),
                        ),
                        cx,
                    );
                }
            }
            Err(e) => self.notify_error(
                "The database server for agents did not start",
                e.to_string(),
                cx,
            ),
        }
        cx.notify();
    }

    /// What a new terminal of this workspace is given: the server's
    /// address for this workspace and its token, while it runs.
    pub(super) fn mcp_env(&self) -> Vec<(String, String)> {
        match &self.mcp.registered {
            Some((server, key)) => server
                .upgrade()
                .map(|server| server.env(key))
                .unwrap_or_default(),
            None => Vec::new(),
        }
    }

    fn mcp_summaries(&self, cx: &App) -> Vec<ConnectionSummary> {
        let store = self.databases.store.read(cx);
        store
            .connections()
            .into_iter()
            .map(|info| {
                let row = store.connection(&info.id);
                ConnectionSummary {
                    id: agent_id(info.id.scope == Scope::User, &info.id.key),
                    name: info.name.clone(),
                    driver: info.driver.clone(),
                    scope: match info.id.scope {
                        Scope::Workspace => "workspace",
                        Scope::User => "user",
                    },
                    target: row.map(target_words).unwrap_or_default(),
                    read_only: row.is_some_and(|r| r.options.read_only),
                    state: state_words(&info.state),
                    server: info
                        .server
                        .as_ref()
                        .map(|s| server_words(s, info.state == ConnectionState::Connected)),
                }
            })
            .collect()
    }

    fn mcp_job(&mut self, job: Job, cx: &mut Context<Self>) {
        let store = self.databases.store.clone();
        let known = |id: &ConnectionId, cx: &App| store.read(cx).info(id).is_some();
        match job {
            Job::Connections(reply) => {
                let _ = reply.send(self.mcp_summaries(cx));
            }
            Job::Test(agent, reply) => {
                let id = connection_id(&agent);
                if !known(&id, cx) {
                    let _ = reply.send(Err(format!("there is no connection `{agent}`")));
                    return;
                }
                self.mcp.tests.push((id.clone(), reply));
                store.update(cx, |s, cx| s.test(&id, cx));
            }
            Job::Catalog(agent, schema, reply) => {
                let id = connection_id(&agent);
                if !known(&id, cx) {
                    let _ = reply.send(Err(format!("there is no connection `{agent}`")));
                    return;
                }
                self.mcp.catalogs.push(CatalogWait {
                    id,
                    schema,
                    connect_asked: false,
                    read_asked: false,
                    reply,
                });
                self.mcp_catalogs_again(cx);
            }
            Job::Run {
                id,
                key,
                sql,
                limit,
                reply,
            } => {
                let id = connection_id(&id);
                match store.update(cx, |s, cx| s.run_kept(&id, key, &sql, limit, cx)) {
                    Some(request) => {
                        self.mcp.runs.insert(request, reply);
                    }
                    None => {
                        let _ = reply.send(Err(weep_db::Error::new("there is no such connection")));
                    }
                }
            }
            Job::Fetch {
                id,
                key,
                from,
                limit,
                reply,
            } => {
                let id = connection_id(&id);
                match store.update(cx, |s, cx| s.fetch(&id, key, from, limit, cx)) {
                    Some(request) => {
                        self.mcp.fetches.insert(request, reply);
                    }
                    None => {
                        let _ = reply.send(Err(weep_db::Error::new(
                            "the connection is closed, and its results with it: run the statement again",
                        )));
                    }
                }
            }
            Job::Cancel(agent, reply) => {
                let id = connection_id(&agent);
                let found = known(&id, cx);
                if found {
                    store.update(cx, |s, cx| s.cancel(&id, cx));
                }
                let _ = reply.send(found);
            }
            Job::Discard(agent, key) => {
                let id = connection_id(&agent);
                store.update(cx, |s, _| s.discard(&id, key));
            }
            Job::Ask(ask, timeout, reply) => {
                self.mcp.next_ask += 1;
                let id = self.mcp.next_ask;
                self.mcp.asks.push(AgentAsk { id, ask, reply });
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(timeout).await;
                    let _ = this.update(cx, |this, cx| this.mcp_answer(id, Answer::NoAnswer, cx));
                })
                .detach();
                cx.notify();
            }
            Job::Written(note) => {
                store.update(cx, |s, cx| s.reload_now(cx));
                self.notify(Level::Info, note, None, cx);
            }
            Job::History(agent, query, reply) => {
                let id = connection_id(&agent);
                if !known(&id, cx) {
                    let _ = reply.send(Err(format!("there is no connection `{agent}`")));
                    return;
                }
                let Some((config, root)) = self.history_place(&id, cx) else {
                    let _ = reply.send(Ok(Vec::new()));
                    return;
                };
                // The file is read off the main thread.
                cx.background_spawn(async move {
                    let runs = weep_db::history::recent(&config, &root, &id.key, &query);
                    let _ = reply.send(Ok(runs));
                })
                .detach();
            }
            Job::Import(agent, job, reply) => {
                self.mcp.import_waits.push(ImportWait {
                    id: connection_id(&agent),
                    job,
                    connect_asked: false,
                    reply,
                });
                self.mcp_imports_again(cx);
            }
        }
    }

    /// An agent's import ended: the answer, the catalog read again so the
    /// table and its rows show, and the user told.
    fn on_mcp_import_event(&mut self, event: &ImportEvent, cx: &mut Context<Self>) {
        let Some(result) = &event.result else { return };
        let Some((table, reply)) = self.mcp.imports.remove(&event.request) else {
            return;
        };
        match result {
            Ok(done) => {
                let connection = event.connection.clone();
                self.databases
                    .store
                    .update(cx, |s, cx| s.refresh(&connection, None, cx));
                self.notify(
                    Level::Info,
                    format!(
                        "An agent imported {} rows into “{table}”",
                        weep_db::grid::thousands(done.rows)
                    ),
                    None,
                    cx,
                );
                let _ = reply.send(Ok(done.clone()));
            }
            Err(failed) => {
                let _ = reply.send(Err(failed.words()));
            }
        }
    }

    /// The user's answer to an asked call (or the time's end).
    pub(super) fn mcp_answer(&mut self, id: u64, answer: Answer, cx: &mut Context<Self>) {
        if let Some(at) = self.mcp.asks.iter().position(|a| a.id == id) {
            let ask = self.mcp.asks.remove(at);
            let _ = ask.reply.send(answer);
            cx.notify();
        }
    }

    fn on_mcp_store_event(&mut self, event: &StoreEvent, cx: &mut Context<Self>) {
        match event {
            StoreEvent::Ran {
                request, result, ..
            } => {
                if let Some(reply) = self.mcp.runs.remove(request) {
                    let _ = reply.send(result.clone());
                }
                // A connection that closed under an import ends it so.
                if let Some((_, reply)) = self.mcp.imports.remove(request) {
                    let _ = reply.send(Err(match result {
                        Err(e) => format!("{}. Nothing was imported", e.message),
                        Ok(_) => "the import ended without an answer".into(),
                    }));
                }
            }
            StoreEvent::Fetched {
                request, result, ..
            } => {
                if let Some(reply) = self.mcp.fetches.remove(request) {
                    let _ = reply.send(result.clone());
                }
            }
            StoreEvent::Tested {
                connection, result, ..
            } => {
                let (answered, waiting): (Vec<_>, Vec<_>) = self
                    .mcp
                    .tests
                    .drain(..)
                    .partition(|(id, _)| id == connection);
                self.mcp.tests = waiting;
                for (_, reply) in answered {
                    let _ = reply.send(result.clone().map(|(info, took)| Tested {
                        server: server_words(&info, true),
                        took,
                    }));
                }
            }
            StoreEvent::Connection(_) | StoreEvent::Connections | StoreEvent::Closed { .. } => {
                self.mcp_catalogs_again(cx);
                self.mcp_imports_again(cx);
            }
            _ => {}
        }
    }

    /// Starts the agents' imports whose connection is open, and opens the
    /// others' (once, the user asked for a password as at any connect).
    fn mcp_imports_again(&mut self, cx: &mut Context<Self>) {
        if self.mcp.import_waits.is_empty() {
            return;
        }
        let store = self.databases.store.clone();
        for mut wait in std::mem::take(&mut self.mcp.import_waits) {
            let step = match store.read(cx).info(&wait.id) {
                Some(info) => import_step(&info.state, wait.connect_asked),
                None => ImportStep::Refuse("the connection is gone".into()),
            };
            match step {
                ImportStep::Start => {
                    let ImportWait { id, job, reply, .. } = wait;
                    let table = job.table.clone();
                    let cancel = Arc::new(std::sync::atomic::AtomicBool::new(false));
                    match store.update(cx, |s, cx| s.import(&id, job, cancel, cx)) {
                        Some(request) => {
                            self.mcp.imports.insert(request, (table, reply));
                        }
                        None => {
                            let _ = reply.send(Err("the connection closed".into()));
                        }
                    }
                }
                ImportStep::Connect => {
                    wait.connect_asked = true;
                    let id = wait.id.clone();
                    self.mcp.import_waits.push(wait);
                    store.update(cx, |s, cx| s.connect(&id, cx));
                }
                ImportStep::Wait => self.mcp.import_waits.push(wait),
                ImportStep::Refuse(words) => {
                    let _ = wait.reply.send(Err(words));
                }
            }
        }
    }

    /// Answers the catalogs asked for that are there, and moves the others
    /// on: a connect, then a read of the schema asked for.
    fn mcp_catalogs_again(&mut self, cx: &mut Context<Self>) {
        if self.mcp.catalogs.is_empty() {
            return;
        }
        let store = self.databases.store.clone();
        let waits = std::mem::take(&mut self.mcp.catalogs);
        for mut wait in waits {
            let Some(info) = store.read(cx).info(&wait.id) else {
                let _ = wait.reply.send(Err("the connection is gone".into()));
                continue;
            };
            let catalog = info.catalog.as_deref().cloned();
            // The schema by its key, or by its name alone.
            let schema_key = |c: &Catalog, k: &str| {
                c.schema(k)
                    .or_else(|| c.schemas.iter().find(|s| s.name == k))
                    .map(|s| (s.key(), s.loaded))
            };
            let done = match (&catalog, &wait.schema) {
                (Some(c), None) => Some(Ok(c.clone())),
                (Some(c), Some(k)) if schema_key(c, k).is_some_and(|(_, loaded)| loaded) => {
                    Some(Ok(c.clone()))
                }
                _ => None,
            };
            if let Some(done) = done {
                let _ = wait.reply.send(done);
                continue;
            }
            match &info.state {
                ConnectionState::Failed(words) if wait.connect_asked => {
                    let _ = wait.reply.send(Err(words.clone()));
                    continue;
                }
                ConnectionState::Disconnected | ConnectionState::Failed(_) => {
                    if wait.connect_asked {
                        let _ = wait.reply.send(Err("the connection did not open".into()));
                        continue;
                    }
                    wait.connect_asked = true;
                    let id = wait.id.clone();
                    store.update(cx, |s, cx| s.connect(&id, cx));
                }
                ConnectionState::Connected if info.busy == crate::database_store::Busy::Idle => {
                    if wait.read_asked {
                        // Read and still not there: what is known answers.
                        let answer = match (&catalog, &info.read_error) {
                            (_, Some(error)) => Err(error.clone()),
                            (Some(c), None) => Ok(c.clone()),
                            (None, None) => Err("the database's catalog could not be read".into()),
                        };
                        let _ = wait.reply.send(answer);
                        continue;
                    }
                    wait.read_asked = true;
                    let id = wait.id.clone();
                    let key = match (&catalog, &wait.schema) {
                        (Some(c), Some(k)) => schema_key(c, k).map_or(k.clone(), |(key, _)| key),
                        (_, Some(k)) => k.clone(),
                        (_, None) => String::new(),
                    };
                    let schema = (!key.is_empty()).then_some(key);
                    store.update(cx, |s, cx| s.refresh(&id, schema.as_deref(), cx));
                }
                // Connecting (or the password asked), or reading: wait.
                _ => {}
            }
            self.mcp.catalogs.push(wait);
        }
    }

    /// `weep/database/mcp/write-config`: the workspace's `.mcp.json` with
    /// the server's entry, everything else in it kept.
    fn database_mcp_write_config(
        &mut self,
        _: &DatabaseMcpWriteConfig,
        _window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let path = self.root.join(weep_mcp::config::FILE);
        let existing = std::fs::read_to_string(&path).ok();
        let text = match weep_mcp::config::with_entry(existing.as_deref()) {
            Ok(text) => text,
            Err(e) => {
                self.notify_error("The file was not written", e, cx);
                return;
            }
        };
        if let Err(e) = std::fs::write(&path, text) {
            self.notify_error(
                "The file was not written",
                format!("{}: {e}", path.display()),
                cx,
            );
            return;
        }
        let state = if enabled(cx) {
            "Start the agent in a new terminal of WEEP: its WEEP_MCP_URL and WEEP_MCP_TOKEN name the server"
        } else {
            "It names the server through WEEP_MCP_URL and WEEP_MCP_TOKEN, which WEEP's terminals have once weep.database.mcp.enabled is on"
        };
        self.notify(
            Level::Success,
            format!("Wrote {}", weep_mcp::config::FILE),
            Some(state.to_string()),
            cx,
        );
    }

    // ---- the asked calls on the screen ---------------------------------------------

    /// The asked calls, newest at the bottom: over the window's bottom
    /// right in the Fleet skin, under the toolbar's right in the tui skin
    /// (whose toasts take the bottom right).
    pub(super) fn mcp_overlay(
        &self,
        theme: &Theme,
        m: &Metrics,
        entity: Entity<Workspace>,
        cx: &App,
    ) -> Option<AnyElement> {
        if self.mcp.asks.is_empty() {
            return None;
        }
        let asks: Vec<(u64, Ask)> = self
            .mcp
            .asks
            .iter()
            .map(|a| (a.id, a.ask.clone()))
            .collect();
        if Skin::current(cx) == Skin::Tui {
            return Some(render_tui(asks, theme, m, entity, cx));
        }
        let cards = asks.into_iter().map(|(id, ask)| {
            let allow = {
                let entity = entity.clone();
                crate::dialog::button(
                    ElementId::NamedInteger("mcp-allow".into(), id),
                    "Allow".into(),
                    ButtonKind::Primary,
                    false,
                    theme,
                    m,
                )
                .on_click(move |_, _, cx| {
                    entity.update(cx, |this, cx| this.mcp_answer(id, Answer::Allow, cx))
                })
            };
            let deny = {
                let entity = entity.clone();
                crate::dialog::button(
                    ElementId::NamedInteger("mcp-deny".into(), id),
                    "Deny".into(),
                    ButtonKind::Secondary,
                    false,
                    theme,
                    m,
                )
                .on_click(move |_, _, cx| {
                    entity.update(cx, |this, cx| this.mcp_answer(id, Answer::Deny, cx))
                })
            };
            let sql = ask.sql.clone().map(|sql| {
                div()
                    .id(ElementId::NamedInteger("mcp-sql".into(), id))
                    .max_h(px(m.notification_line * PROMPT_SQL_LINES as f32))
                    .overflow_y_scroll()
                    .px(px(m.notification_message_pad))
                    .rounded(px(m.button_radius))
                    .bg(theme.notification_bg_unread)
                    .font_family(theme.mono_font.clone())
                    .whitespace_normal()
                    .children(
                        sql.lines()
                            .map(|line| div().child(SharedString::from(line.to_string())))
                            .collect::<Vec<_>>(),
                    )
            });
            div()
                .id(ElementId::NamedInteger("mcp-ask".into(), id))
                .occlude()
                .w(px(m.notifications_width))
                .px(px(m.notification_pad_x))
                .pt(px(m.notification_pad_top))
                .pb(px(m.notification_pad_bottom))
                .rounded(px(m.popup_radius))
                .border_1()
                .border_color(theme.popup_border)
                .bg(theme.popup_bg)
                .shadow(vec![gpui::BoxShadow {
                    color: theme.shadow_medium,
                    offset: gpui::point(px(0.), px(m.popup_shadow_offset_y)),
                    blur_radius: px(m.popup_shadow_blur),
                    spread_radius: px(0.),
                    inset: false,
                }])
                .flex()
                .flex_col()
                .gap(px(m.notification_icon_gap))
                .line_height(px(m.notification_line))
                .text_color(theme.notification_text)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(m.notification_icon_gap))
                        .child(icon("expui/status/warning", m.icon_size, theme.warning))
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .child(format!("An agent asks: {}", ask.what)),
                        ),
                )
                .child(div().text_color(theme.text_secondary).child(ask_line(&ask)))
                .children(sql)
                .child(
                    div()
                        .flex()
                        .justify_end()
                        .gap(px(m.notification_icon_gap))
                        .child(deny)
                        .child(allow),
                )
        });
        // The frame rate counter, on by default, is painted over all in the
        // same corner: it hid Allow and Deny.
        let below = crate::frame_meter::top_in_fleet(m, cx).unwrap_or(m.status_bar_height);
        Some(
            div()
                .absolute()
                .right(px(m.notifications_right))
                .bottom(px(below + m.notifications_top_gap))
                .flex()
                .flex_col()
                .gap(px(m.toast_gap))
                .font_family(theme.ui_font.clone())
                .text_size(px(m.ui_font_size))
                .children(cards)
                .into_any_element(),
        )
    }
}

/// The lines of an asked call's box in the tui skin: the line under the
/// title, then the SQL cut at [`PROMPT_SQL_LINES`].
pub(super) fn tui_lines(ask: &Ask, cols: usize) -> Vec<String> {
    let mut out = skin::wrap(&ask_line(ask), cols);
    if let Some(sql) = &ask.sql {
        let lines = skin::wrap(sql, cols);
        let cut = lines.len() > PROMPT_SQL_LINES;
        out.extend(lines.into_iter().take(PROMPT_SQL_LINES));
        if cut {
            out.push("…".to_string());
        }
    }
    out
}

/// The asked calls as boxes on the grid, under the toolbar's right.
fn render_tui(
    asks: Vec<(u64, Ask)>,
    theme: &Theme,
    m: &Metrics,
    entity: Entity<Workspace>,
    cx: &App,
) -> AnyElement {
    let cell = skin::Cell::current(cx);
    let cols = ((m.toast_width / cell.w).round() as usize).max(24);
    let theme = theme.clone();
    let m = *m;
    skin::with_window(move |window, _| {
        let viewport = window.viewport_size();
        let win_cols = skin::Cell::fit(viewport.width, cell.w);
        let cols = cols.min(win_cols.saturating_sub(2)).max(12);
        let inner = cols.saturating_sub(4);
        let boxes = asks.into_iter().map(|(id, ask)| {
            let lines = tui_lines(&ask, inner);
            // Title, lines, a blank row and the buttons, in the frame.
            let rows = lines.len() + 5;
            let on = |answer: Answer| {
                let entity = entity.clone();
                move |_: &gpui::ClickEvent, _: &mut Window, cx: &mut App| {
                    entity.update(cx, |this, cx| this.mcp_answer(id, answer, cx))
                }
            };
            let body = div()
                .size_full()
                .flex()
                .flex_col()
                .child(
                    div()
                        .h(px(cell.h))
                        .flex()
                        .whitespace_nowrap()
                        .child(
                            div()
                                .w(cell.cols(2))
                                .flex_shrink_0()
                                .text_color(theme.warning)
                                .child("▌"),
                        )
                        .child(
                            div()
                                .font_weight(gpui::FontWeight::SEMIBOLD)
                                .text_color(theme.popup_text)
                                .child(format!("An agent asks: {}", ask.what)),
                        ),
                )
                .children(lines.into_iter().map(|line| {
                    div()
                        .h(px(cell.h))
                        .pl(cell.cols(2))
                        .whitespace_nowrap()
                        .text_color(theme.text_secondary)
                        .child(SharedString::from(line))
                }))
                .child(div().h(px(cell.h)))
                .child(
                    div()
                        .h(px(cell.h))
                        .flex()
                        .justify_end()
                        .gap(cell.cols(1))
                        .child(
                            crate::dialog::tui_button(
                                ElementId::NamedInteger("mcp-deny".into(), id),
                                "Deny",
                                ButtonKind::Secondary,
                                false,
                                &theme,
                                cell,
                            )
                            .on_click(on(Answer::Deny)),
                        )
                        .child(
                            crate::dialog::tui_button(
                                ElementId::NamedInteger("mcp-allow".into(), id),
                                "Allow",
                                ButtonKind::Primary,
                                false,
                                &theme,
                                cell,
                            )
                            .on_click(on(Answer::Allow)),
                        ),
                )
                .into_any_element();
            skin::boxed(
                cell,
                cols,
                rows,
                Vec::new(),
                Vec::new(),
                body,
                theme.popup_bg,
                theme.border,
                &theme,
                m,
            )
            .id(ElementId::NamedInteger("mcp-ask".into(), id))
            .occlude()
        });
        div()
            .absolute()
            .left(cell.cols(win_cols.saturating_sub(cols + 2)))
            .top(cell.rows(2))
            .flex()
            .flex_col()
            .children(boxes)
            .into_any_element()
    })
    .into_any_element()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ask(sql: Option<&str>) -> Ask {
        Ask {
            tool: "run_sql".into(),
            connection: "Shop".into(),
            categories: vec![Category::ReadData, Category::WriteData],
            what: "Run SQL".into(),
            sql: sql.map(str::to_string),
        }
    }

    /// The catalog kept on the disk answers for the schema with the
    /// connection closed: the import opens it, once.
    #[test]
    fn an_import_opens_its_connection_once() {
        use super::{import_step, ImportStep};
        use crate::database_store::ConnectionState as State;
        assert_eq!(
            import_step(&State::Disconnected, false),
            ImportStep::Connect
        );
        let lost = State::Failed("lost".into());
        assert_eq!(import_step(&lost, false), ImportStep::Connect);
        assert_eq!(import_step(&State::Connecting, true), ImportStep::Wait);
        assert_eq!(import_step(&State::Connected, true), ImportStep::Start);
        assert_eq!(import_step(&lost, true), ImportStep::Refuse("lost".into()));
        assert!(matches!(
            import_step(&State::Disconnected, true),
            ImportStep::Refuse(_)
        ));
    }

    #[test]
    fn a_prompt_says_the_tool_the_connection_and_the_categories() {
        assert_eq!(
            ask_line(&ask(None)),
            "run_sql on Shop: needs to read data and change data"
        );
        assert_eq!(
            categories_words(&[
                Category::ReadSchema,
                Category::ReadData,
                Category::WriteSchema
            ]),
            "read the schema, read data and change the schema"
        );
    }

    #[test]
    fn the_tui_box_cuts_a_long_text() {
        let long: Vec<String> = (0..30).map(|i| format!("SELECT {i};")).collect();
        let lines = tui_lines(&ask(Some(&long.join("\n"))), 60);
        assert_eq!(lines.len(), 1 + PROMPT_SQL_LINES + 1);
        assert_eq!(lines.last().map(String::as_str), Some("…"));
        let short = tui_lines(&ask(Some("SELECT 1")), 60);
        assert_eq!(
            short,
            [
                "run_sql on Shop: needs to read data and change data",
                "SELECT 1"
            ]
        );
    }

    #[test]
    fn an_agents_id_names_the_store_connection() {
        assert_eq!(connection_id("abc").scope, Scope::Workspace);
        let user = connection_id("user:abc");
        assert_eq!((user.scope, user.key.as_str()), (Scope::User, "abc"));
        assert_eq!(connection_id(&agent_id(true, "k")), user_k());
    }

    fn user_k() -> ConnectionId {
        ConnectionId {
            scope: Scope::User,
            key: "k".into(),
        }
    }
}
