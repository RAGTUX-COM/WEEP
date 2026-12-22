//! The import form (the databases revisit's step 13): a data file into a
//! table of a connection. It sits at the right of the file's table, in the
//! file's own tab (`workspace/tables.rs` hosts it), so the grid beside it is
//! the source as it will be read; no dialog opens. WEEP's own form on
//! Fleet's tokens; every size is an estimate (`docs/fleet-probe.md`, "The
//! database tools").
//!
//! From top to bottom: the source's reading (a CSV file's delimiter, quote
//! and header; a sheet's header; the sheet itself is chosen above the
//! grid), the target (connection, schema, an existing table or a new one
//! by name), the columns (each source column with its type, mapped to a
//! target column or skipped; for a new table its name and its type in the
//! connection's dialect), what keeps the import from starting, and Import
//! with its progress and Cancel. The logic is `weep_db::import`'s.
//!
//! Nothing is read until the form opens: the file is inspected off the main
//! thread, the catalog is the store's (the cache's before a connect), and
//! nothing connects unless Connect is clicked.

use crate::database_store::{
    ConnectionId, ConnectionState, DatabaseStore, ImportEvent, RequestId, StoreEvent,
};
use crate::input::{InputEvent, TextInput};
use crate::menu::MenuEntry;
use crate::skin::{self, Skin};
use crate::theme::{Metrics, Theme};
use gpui::{
    div, prelude::*, px, App, ClickEvent, Context, Entity, EventEmitter, FocusHandle, Focusable,
    Hsla, Pixels, Point, ScrollHandle, SharedString, Subscription, Task, Window,
};
use std::cell::RefCell;
use std::path::PathBuf;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use weep_db::catalog::{Catalog, Schema, TableKind};
use weep_db::csv::Quote;
use weep_db::datafile::{self, Format, Source};
use weep_db::import::{self, Kind, Problem};
use weep_db::{Column, Driver};

// Estimates, in Fleet-skin pixels at zoom 1 (`docs/fleet-probe.md`).
/// The form's width at the table's right.
pub const IMPORT_FORM_WIDTH: f32 = 380.;
/// Its inset, and the gap between a label and its control.
pub const IMPORT_FORM_PAD: f32 = 12.;
/// A row's height: a choice, a field, a column's mapping.
pub const IMPORT_FORM_ROW: f32 = 28.;
/// A section's gap above its title.
pub const IMPORT_FORM_SECTION_GAP: f32 = 12.;
/// The labels' column.
pub const IMPORT_FORM_LABEL: f32 = 84.;

/// What the form asks its host.
pub enum ImportFormEvent {
    /// A menu of choices at a window position.
    Menu {
        at: Point<Pixels>,
        entries: Rc<RefCell<Vec<MenuEntry>>>,
    },
    /// The source's reading changed: the table shows it so, and the host
    /// hands the form the file again (`set_source`).
    Options(datafile::Options),
    Close,
}

/// The table rows go into.
#[derive(Clone, Debug, PartialEq, Eq)]
enum Target {
    Existing(String),
    New,
}

/// A source column's place in the target.
struct Mapped {
    /// An existing table's column it goes to; None: skipped.
    target: Option<String>,
    /// A new table: the column is made, under `name`, of `type_name`.
    include: bool,
    name: Entity<TextInput>,
    type_name: String,
}

struct Running {
    connection: ConnectionId,
    request: RequestId,
    cancel: Arc<AtomicBool>,
    rows: usize,
}

pub struct ImportForm {
    store: Entity<DatabaseStore>,
    path: PathBuf,
    options: datafile::Options,
    format: Format,
    /// What the last inspection found.
    columns: Vec<Column>,
    kinds: Vec<Kind>,
    rows: usize,
    has_header: bool,
    delimiter: Option<char>,
    source_error: Option<String>,
    inspecting: Option<Task<()>>,
    connection: Option<ConnectionId>,
    /// `Schema::key`.
    schema: Option<String>,
    target: Target,
    new_name: Entity<TextInput>,
    map: Vec<Mapped>,
    /// The mapping was made with the target table's columns at hand (an
    /// existing table's may come only with a connect).
    mapped_with_targets: bool,
    _name_subscriptions: Vec<Subscription>,
    running: Option<Running>,
    /// The last import's words, and whether it went well.
    outcome: Option<(bool, String)>,
    focus_handle: FocusHandle,
    scroll: ScrollHandle,
    _subscriptions: Vec<Subscription>,
    /// The file's document where it is open as text (a CSV or TSV file):
    /// with unsaved changes the import, which reads the file on disk, waits
    /// for a save (step 17).
    document: Option<(gpui::WeakEntity<crate::document::Document>, bool)>,
    _document: Option<Subscription>,
}

impl EventEmitter<ImportFormEvent> for ImportForm {}

impl Focusable for ImportForm {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

/// A file's name as a table's: its stem, what is not a letter, a digit or
/// `_` made `_`.
pub fn table_name_for(path: &std::path::Path) -> String {
    let stem = path
        .file_stem()
        .map(|s| s.to_string_lossy().into_owned())
        .unwrap_or_default();
    let name: String = stem
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    match name.chars().next() {
        Some(c) if c.is_ascii_digit() => format!("t_{name}"),
        Some(_) => name,
        None => "imported".into(),
    }
}

/// The schema a new import goes into first: the current one, else the
/// first loaded one that is not the database's own.
fn default_schema(catalog: &Catalog) -> Option<String> {
    let usable = |s: &&Schema| s.loaded && !s.system;
    catalog
        .schemas
        .iter()
        .filter(usable)
        .find(|s| s.current)
        .or_else(|| catalog.schemas.iter().find(usable))
        .map(Schema::key)
}

/// What the form says while the file has unsaved changes: the import reads
/// the file on disk, the table beside it the editor's text.
pub const UNSAVED: &str =
    "The file has unsaved changes: save it, and the import reads what the table shows";

impl ImportForm {
    /// The form for `path` read with `options`; `target` the connection,
    /// schema key and table it was opened for (the Database tool's row).
    pub fn new(
        store: Entity<DatabaseStore>,
        path: PathBuf,
        options: datafile::Options,
        target: Option<(ConnectionId, Option<String>, Option<String>)>,
        cx: &mut Context<Self>,
    ) -> Self {
        let new_name = cx.new(|cx| {
            let mut input = TextInput::new("Table name", cx);
            input.set_text_at_end(&table_name_for(&path), cx);
            input
        });
        let mut subscriptions = vec![
            cx.subscribe(&new_name, |this, _, event: &InputEvent, cx| {
                if *event == InputEvent::Changed {
                    this.outcome = None;
                    cx.notify();
                }
            }),
            cx.observe(&store, |this, _, cx| {
                this.follow_catalog(cx);
                cx.notify();
            }),
            cx.subscribe(&store, Self::on_import_event),
        ];
        subscriptions.push(cx.subscribe(&store, |this, _, event: &StoreEvent, cx| {
            // The connection went before the import ended.
            if let StoreEvent::Ran {
                request, result, ..
            } = event
            {
                if this.running.as_ref().map(|r| r.request) == Some(*request) {
                    this.running = None;
                    let words = match result {
                        Err(e) => format!("{e}. Nothing was imported"),
                        Ok(_) => "Ended".into(),
                    };
                    this.outcome = Some((false, words));
                    cx.notify();
                }
            }
        }));
        let format = Format::of(&path).unwrap_or(Format::Csv);
        let connections = store.read(cx).connections();
        let (connection, schema, table) = match target {
            Some((connection, schema, table)) => (Some(connection), schema, table),
            // The only connection, when there is one.
            None if connections.len() == 1 => (Some(connections[0].id.clone()), None, None),
            None => (None, None, None),
        };
        let mut form = ImportForm {
            store,
            path,
            options,
            format,
            columns: Vec::new(),
            kinds: Vec::new(),
            rows: 0,
            has_header: false,
            delimiter: None,
            source_error: None,
            inspecting: None,
            connection: None,
            schema: None,
            target: match &table {
                Some(table) => Target::Existing(table.clone()),
                None => Target::New,
            },
            new_name,
            map: Vec::new(),
            mapped_with_targets: false,
            _name_subscriptions: Vec::new(),
            running: None,
            outcome: None,
            focus_handle: cx.focus_handle(),
            scroll: ScrollHandle::new(),
            _subscriptions: subscriptions,
            document: None,
            _document: None,
        };
        if let Some(connection) = connection {
            form.connection = Some(connection);
            form.schema = schema.or_else(|| form.catalog(cx).as_deref().and_then(default_schema));
        }
        form.inspect(cx);
        form
    }

    /// The file is read with `options` now (the host's table changed it).
    pub fn set_source(&mut self, options: datafile::Options, cx: &mut Context<Self>) {
        if options != self.options {
            self.options = options;
            self.inspect(cx);
        }
    }

    /// The file's open document: its unsaved changes keep the import from
    /// starting, and its save reads the file again.
    pub fn watch_document(
        &mut self,
        document: Entity<crate::document::Document>,
        cx: &mut Context<Self>,
    ) {
        let dirty = document.read(cx).is_dirty();
        self.document = Some((document.downgrade(), dirty));
        self._document = Some(cx.observe(&document, |this, document, cx| {
            let dirty = document.read(cx).is_dirty();
            let was = this.document.as_ref().is_some_and(|(_, d)| *d);
            if let Some((_, d)) = &mut this.document {
                *d = dirty;
            }
            if was && !dirty {
                // Saved: the disk has what the table shows now.
                this.inspect(cx);
            }
            cx.notify();
        }));
        cx.notify();
    }

    /// The file's text in its editor differs from the file on disk.
    fn unsaved(&self, cx: &App) -> bool {
        self.document
            .as_ref()
            .and_then(|(d, _)| d.upgrade())
            .is_some_and(|d| d.read(cx).is_dirty())
    }

    /// Whether an import runs (the host keeps the form while it does).
    pub fn is_running(&self) -> bool {
        self.running.is_some()
    }

    /// Reads the file's columns and their kinds off the main thread.
    fn inspect(&mut self, cx: &mut Context<Self>) {
        let path = self.path.clone();
        let options = self.options.clone();
        let work = cx.background_spawn(async move {
            let source = Source::open(&path, &options)?;
            let kinds = import::source_kinds(&source)?;
            let delimiter = source.delimiter();
            Ok::<_, weep_db::Error>((
                source.columns(),
                kinds,
                source.rows(),
                source.has_header(),
                delimiter,
            ))
        });
        self.inspecting = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.inspecting = None;
                match result {
                    Ok((columns, kinds, rows, header, delimiter)) => {
                        this.source_error = None;
                        this.columns = columns;
                        this.kinds = kinds;
                        this.rows = rows;
                        this.has_header = header;
                        this.delimiter = delimiter;
                    }
                    Err(e) => {
                        this.source_error = Some(e.to_string());
                        this.columns.clear();
                        this.kinds.clear();
                    }
                }
                this.remap(cx);
            })
            .ok();
        }));
        cx.notify();
    }

    fn info(&self, cx: &App) -> Option<crate::database_store::ConnectionInfo> {
        self.store.read(cx).info(self.connection.as_ref()?)
    }

    fn driver(&self, cx: &App) -> Driver {
        self.info(cx).map(|i| i.driver).unwrap_or_default()
    }

    fn catalog(&self, cx: &App) -> Option<Arc<Catalog>> {
        self.store.read(cx).catalog(self.connection.as_ref()?)
    }

    fn schema_of<'a>(&self, catalog: &'a Catalog) -> Option<&'a Schema> {
        let key = self.schema.as_deref()?;
        catalog.schemas.iter().find(|s| s.key() == key)
    }

    /// The existing table's columns, when the target is one the catalog has.
    fn target_columns(&self, cx: &App) -> Option<Vec<weep_db::catalog::Column>> {
        let Target::Existing(name) = &self.target else {
            return None;
        };
        let catalog = self.catalog(cx)?;
        let table = self.schema_of(&catalog)?.table(name)?;
        Some(table.columns.clone())
    }

    /// A catalog that came after the form opened (a connect): its default
    /// schema chosen, an existing table's columns mapped.
    fn follow_catalog(&mut self, cx: &mut Context<Self>) {
        if self.connection.is_none() || self.running.is_some() {
            return;
        }
        if self.schema.is_none() {
            self.schema = self.catalog(cx).as_deref().and_then(default_schema);
        }
        let targets_known = self.target_columns(cx).is_some();
        if matches!(self.target, Target::Existing(_))
            && !self.mapped_with_targets
            && targets_known
            && !self.columns.is_empty()
        {
            self.remap(cx);
        }
    }

    /// The mapping made again: by name for an existing table, every column
    /// under its own name and inferred type for a new one.
    fn remap(&mut self, cx: &mut Context<Self>) {
        let driver = self.driver(cx);
        let targets = self.target_columns(cx);
        self.mapped_with_targets = targets.is_some();
        let targets = targets.unwrap_or_default();
        self._name_subscriptions.clear();
        let auto = import::auto_map(&self.columns, &targets);
        let mut map = Vec::with_capacity(self.columns.len());
        for (ix, column) in self.columns.iter().enumerate() {
            let name = cx.new(|cx| {
                let mut input = TextInput::new("Column name", cx);
                input.set_text_at_end(&column.name, cx);
                input
            });
            self._name_subscriptions.push(cx.subscribe(
                &name,
                |this, _, event: &InputEvent, cx| {
                    if *event == InputEvent::Changed {
                        this.outcome = None;
                        cx.notify();
                    }
                },
            ));
            let kind = self.kinds.get(ix).copied().unwrap_or(Kind::Text);
            map.push(Mapped {
                target: auto.get(ix).cloned().flatten(),
                include: true,
                name,
                type_name: kind.sql(&driver),
            });
        }
        self.map = map;
        self.outcome = None;
        cx.notify();
    }

    fn mapping(&self, cx: &App) -> Vec<Option<String>> {
        self.map
            .iter()
            .map(|m| match self.target {
                Target::Existing(_) => m.target.clone(),
                Target::New => m.include.then(|| m.name.read(cx).text().trim().to_string()),
            })
            .collect()
    }

    fn table_name(&self, cx: &App) -> String {
        match &self.target {
            Target::Existing(name) => name.clone(),
            Target::New => self.new_name.read(cx).text().trim().to_string(),
        }
    }

    /// What keeps the import from starting, in the form's words.
    fn problems(&self, cx: &App) -> Vec<String> {
        if self.unsaved(cx) {
            return vec![UNSAVED.into()];
        }
        if self.connection.is_none() {
            return vec!["Choose a connection".into()];
        }
        if self.schema.is_none() {
            return vec!["Choose a schema (connect to read the connection's schemas)".into()];
        }
        if self.columns.is_empty() {
            return Vec::new();
        }
        let existing = self.target_columns(cx);
        if matches!(self.target, Target::Existing(_)) && existing.is_none() {
            return vec!["The table is not in the catalog: refresh the connection".into()];
        }
        let mut problems: Vec<String> = import::check(
            &self.columns,
            &self.mapping(cx),
            &self.table_name(cx),
            existing.as_deref().unwrap_or_default(),
            self.target == Target::New,
        )
        .iter()
        .map(Problem::words)
        .collect();
        if self.target == Target::New {
            let name = self.table_name(cx);
            let taken = self
                .catalog(cx)
                .and_then(|c| self.schema_of(&c).map(|s| s.table(&name).is_some()))
                .unwrap_or(false);
            if taken {
                problems.push(format!(
                    "“{name}” is a table already: choose it as the target"
                ));
            }
        }
        problems
    }

    fn job(&self, cx: &App) -> Option<(ConnectionId, import::Job)> {
        let connection = self.connection.clone()?;
        let catalog = self.catalog(cx)?;
        let schema = self.schema_of(&catalog)?;
        let mapping = self.mapping(cx);
        let existing = self.target_columns(cx).unwrap_or_default();
        let pairs: Vec<(usize, String, String)> = mapping
            .iter()
            .enumerate()
            .filter_map(|(ix, target)| {
                let target = target.clone()?;
                let type_name = match self.target {
                    Target::New => self.map[ix].type_name.clone(),
                    Target::Existing(_) => existing
                        .iter()
                        .find(|c| c.name == target)
                        .map(|c| c.type_name.clone())
                        .unwrap_or_default(),
                };
                Some((ix, target, type_name))
            })
            .collect();
        let create = (self.target == Target::New).then(|| {
            pairs
                .iter()
                .map(|(_, name, type_name)| (name.clone(), type_name.clone()))
                .collect()
        });
        Some((
            connection,
            import::Job {
                path: self.path.clone(),
                options: self.options.clone(),
                schema: Some(schema.name.clone()),
                table: self.table_name(cx),
                create,
                pairs,
            },
        ))
    }

    fn start(&mut self, cx: &mut Context<Self>) {
        if self.running.is_some() || !self.problems(cx).is_empty() || self.columns.is_empty() {
            return;
        }
        let Some((connection, job)) = self.job(cx) else {
            return;
        };
        let cancel = Arc::new(AtomicBool::new(false));
        let request = self.store.update(cx, |store, cx| {
            store.import(&connection, job, cancel.clone(), cx)
        });
        match request {
            Some(request) => {
                self.running = Some(Running {
                    connection,
                    request,
                    cancel,
                    rows: 0,
                });
                self.outcome = None;
            }
            None => self.outcome = Some((false, "Connect first".into())),
        }
        cx.notify();
    }

    fn cancel(&mut self, cx: &mut Context<Self>) {
        if let Some(running) = &self.running {
            running.cancel.store(true, Ordering::Relaxed);
            let connection = running.connection.clone();
            self.store
                .update(cx, |store, cx| store.cancel(&connection, cx));
        }
    }

    fn on_import_event(
        &mut self,
        store: Entity<DatabaseStore>,
        event: &ImportEvent,
        cx: &mut Context<Self>,
    ) {
        let Some(running) = &mut self.running else {
            return;
        };
        if running.request != event.request || running.connection != event.connection {
            return;
        }
        if let Some(rows) = event.progress {
            running.rows = rows;
        }
        if let Some(result) = &event.result {
            let connection = running.connection.clone();
            self.running = None;
            self.outcome = Some(match result {
                Ok(done) => {
                    // The new table, or the rows, show in the tool.
                    let schema = self.schema.clone();
                    store.update(cx, |s, cx| s.refresh(&connection, schema.as_deref(), cx));
                    let table = self.table_name(cx);
                    let made = if done.created { "new table " } else { "" };
                    (
                        true,
                        format!(
                            "Imported {} rows into {made}“{table}”",
                            weep_db::grid::thousands(done.rows)
                        ),
                    )
                }
                Err(failed) => (false, failed.words()),
            });
            if self.outcome.as_ref().is_some_and(|(ok, _)| *ok) && self.target == Target::New {
                // Imported again it goes into the table it made.
                self.target = Target::Existing(self.table_name(cx));
            }
        }
        cx.notify();
    }

    // ---- choices -------------------------------------------------------------------

    fn menu(&self, at: Point<Pixels>, entries: Vec<MenuEntry>, cx: &mut Context<Self>) {
        if self.running.is_some() || entries.is_empty() {
            return;
        }
        cx.emit(ImportFormEvent::Menu {
            at,
            entries: Rc::new(RefCell::new(entries)),
        });
    }

    /// A row of the menu that runs `f` on the form.
    fn choice(
        &self,
        label: impl Into<SharedString>,
        cx: &Context<Self>,
        f: impl Fn(&mut ImportForm, &mut Context<ImportForm>) + 'static,
    ) -> MenuEntry {
        let form = cx.entity().downgrade();
        MenuEntry::custom(label, move |_, cx| {
            let _ = form.update(cx, |this, cx| f(this, cx));
        })
    }

    fn connection_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let entries = self
            .store
            .read(cx)
            .connections()
            .into_iter()
            .map(|info| {
                let id = info.id.clone();
                self.choice(
                    format!("{} ({})", info.name, info.driver.name()),
                    cx,
                    move |this, cx| {
                        this.connection = Some(id.clone());
                        this.schema = this.catalog(cx).as_deref().and_then(default_schema);
                        if matches!(this.target, Target::Existing(_)) {
                            this.target = Target::New;
                        }
                        this.remap(cx);
                    },
                )
            })
            .collect();
        self.menu(at, entries, cx);
    }

    fn schema_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let Some(catalog) = self.catalog(cx) else {
            return;
        };
        let entries = catalog
            .schemas
            .iter()
            .filter(|s| s.loaded && !s.system)
            .map(|s| {
                let key = s.key();
                self.choice(key.clone(), cx, move |this, cx| {
                    this.schema = Some(key.clone());
                    if matches!(this.target, Target::Existing(_)) {
                        this.target = Target::New;
                    }
                    this.remap(cx);
                })
            })
            .collect();
        self.menu(at, entries, cx);
    }

    fn table_menu(&mut self, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut entries = vec![self.choice("New table", cx, |this, cx| {
            this.target = Target::New;
            this.remap(cx);
        })];
        if let Some(catalog) = self.catalog(cx) {
            if let Some(schema) = self.schema_of(&catalog) {
                let tables: Vec<String> = schema
                    .tables
                    .iter()
                    .filter(|t| t.kind == TableKind::Table && !t.system)
                    .map(|t| t.name.clone())
                    .collect();
                if !tables.is_empty() {
                    entries.push(MenuEntry::Separator);
                }
                for name in tables {
                    entries.push(self.choice(name.clone(), cx, move |this, cx| {
                        this.target = Target::Existing(name.clone());
                        this.remap(cx);
                    }));
                }
            }
        }
        self.menu(at, entries, cx);
    }

    fn target_menu(&mut self, ix: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let mut entries = vec![self.choice("Skip", cx, move |this, cx| {
            if let Some(m) = this.map.get_mut(ix) {
                m.target = None;
            }
            this.outcome = None;
            cx.notify();
        })];
        entries.push(MenuEntry::Separator);
        for column in self.target_columns(cx).unwrap_or_default() {
            if column.generated {
                continue;
            }
            let name = column.name.clone();
            let label = format!("{} {}", column.name, column.type_name.to_lowercase());
            entries.push(self.choice(label, cx, move |this, cx| {
                if let Some(m) = this.map.get_mut(ix) {
                    m.target = Some(name.clone());
                }
                this.outcome = None;
                cx.notify();
            }));
        }
        self.menu(at, entries, cx);
    }

    fn type_menu(&mut self, ix: usize, at: Point<Pixels>, cx: &mut Context<Self>) {
        let driver = self.driver(cx);
        let kinds = [
            Kind::Integer,
            Kind::Float,
            Kind::Decimal(None),
            Kind::Boolean,
            Kind::Date,
            Kind::Time,
            Kind::Timestamp,
            Kind::Text,
            Kind::Bytes,
        ];
        let mut names: Vec<String> = kinds.iter().map(|k| k.sql(&driver)).collect();
        // The inferred one first where it is none of these (a decimal's
        // precision).
        if let Some(kind) = self.kinds.get(ix) {
            let own = kind.sql(&driver);
            if !names.contains(&own) {
                names.insert(0, own);
            }
        }
        names.dedup();
        let entries = names
            .into_iter()
            .map(|name| {
                self.choice(name.clone(), cx, move |this, cx| {
                    if let Some(m) = this.map.get_mut(ix) {
                        m.type_name = name.clone();
                    }
                    cx.notify();
                })
            })
            .collect();
        self.menu(at, entries, cx);
    }

    fn set_options(&mut self, options: datafile::Options, cx: &mut Context<Self>) {
        if self.running.is_some() {
            return;
        }
        cx.emit(ImportFormEvent::Options(options.clone()));
        self.set_source(options, cx);
    }
}

// ---- drawing ---------------------------------------------------------------------------

/// The form's sizes in either skin.
#[derive(Clone, Copy)]
struct Geo {
    tui: bool,
    pad: f32,
    row: f32,
    gap: f32,
    label: f32,
    char_w: f32,
}

impl Geo {
    fn current(cx: &App) -> Geo {
        let m = cx.global::<Metrics>();
        if Skin::current(cx) == Skin::Tui {
            let cell = skin::Cell::current(cx);
            return Geo {
                tui: true,
                pad: cell.w,
                row: cell.h,
                gap: cell.h,
                label: cell.w * 11.,
                char_w: cell.w,
            };
        }
        Geo {
            tui: false,
            pad: IMPORT_FORM_PAD * m.zoom,
            row: IMPORT_FORM_ROW * m.zoom,
            gap: IMPORT_FORM_SECTION_GAP * m.zoom,
            label: IMPORT_FORM_LABEL * m.zoom,
            char_w: 0.,
        }
    }
}

type OnClick = Box<dyn Fn(&mut ImportForm, Point<Pixels>, &mut Context<ImportForm>)>;

impl ImportForm {
    /// A clickable choice: its text, framed in the Fleet skin, in brackets
    /// in the tui skin; `on` true shows it chosen.
    #[allow(clippy::too_many_arguments)]
    fn chip(
        &self,
        id: impl Into<SharedString>,
        text: impl Into<SharedString>,
        on: bool,
        geo: Geo,
        theme: &Theme,
        cx: &Context<Self>,
        click: OnClick,
    ) -> gpui::Stateful<gpui::Div> {
        let text: SharedString = text.into();
        let entity = cx.entity().downgrade();
        let (bg, fg, border) = match on {
            true => (
                theme.toggle_on_bg,
                theme.toggle_on_text,
                theme.toggle_on_border,
            ),
            false => (
                theme.dropdown_bg,
                theme.dropdown_text,
                theme.dropdown_border,
            ),
        };
        let hovered = theme.ghost_hovered;
        let base = div()
            .id(gpui::ElementId::Name(id.into()))
            .flex_shrink_0()
            .h(px(geo.row))
            .flex()
            .items_center()
            .cursor_pointer()
            .text_color(fg)
            .on_click(move |event: &ClickEvent, _, cx| {
                let at = event.position();
                let _ = entity.update(cx, |this, cx| click(this, at, cx));
            });
        match geo.tui {
            true => base
                .when(on, |d| d.bg(bg))
                .hover(move |s| s.bg(hovered))
                .child(SharedString::from(format!("[{text}]"))),
            false => base
                .px(px(geo.pad / 2.))
                .h(px(geo.row - 4.))
                .rounded(px(4.))
                .border_1()
                .border_color(border)
                .bg(bg)
                .hover(move |s| s.bg(hovered))
                .child(text),
        }
    }

    /// A labelled row.
    fn line(&self, label: &'static str, geo: Geo, theme: &Theme) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(geo.pad / 2.))
            .min_h(px(geo.row))
            .child(
                div()
                    .flex_shrink_0()
                    .w(px(geo.label))
                    .text_color(theme.text_secondary)
                    .child(label),
            )
    }

    fn title(&self, text: &'static str, geo: Geo, theme: &Theme) -> gpui::Div {
        div()
            .mt(px(geo.gap))
            .h(px(geo.row))
            .flex()
            .items_center()
            .text_color(theme.text_primary)
            .font_weight(gpui::FontWeight::SEMIBOLD)
            .child(text)
    }

    fn field(&self, input: &Entity<TextInput>, geo: Geo, theme: &Theme) -> gpui::Div {
        let base = div()
            .flex_1()
            .min_w_0()
            .h(px(geo.row))
            .flex()
            .items_center()
            .overflow_hidden()
            .child(input.clone());
        match geo.tui {
            true => base.bg(theme.input_bg),
            false => base
                .h(px(geo.row - 4.))
                .px(px(6.))
                .rounded(px(4.))
                .border_1()
                .border_color(theme.input_border)
                .bg(theme.input_bg),
        }
    }

    fn source_section(&self, geo: Geo, theme: &Theme, cx: &Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        let name = self
            .path
            .file_name()
            .map(|n| n.to_string_lossy().into_owned())
            .unwrap_or_default();
        let summary = match (&self.source_error, self.inspecting.is_some()) {
            (Some(e), _) => e.clone(),
            (None, true) => format!("{name} · reading…"),
            (None, false) => format!(
                "{name} · {} rows, {} columns",
                weep_db::grid::thousands(self.rows),
                self.columns.len()
            ),
        };
        let color = match self.source_error {
            Some(_) => theme.text_dangerous,
            None => theme.text_secondary,
        };
        out.push(self.title("Source", geo, theme).into_any_element());
        out.push(
            div()
                .text_color(color)
                .min_h(px(geo.row))
                .child(summary)
                .into_any_element(),
        );
        if self.format == Format::Csv {
            let shown = self.options.csv.delimiter.or(self.delimiter);
            let mut delimiters = self.line("Delimiter", geo, theme);
            for (ix, (c, label)) in [(',', ","), (';', ";"), ('\t', "Tab"), ('|', "|")]
                .into_iter()
                .enumerate()
            {
                delimiters = delimiters.child(self.chip(
                    format!("import-delimiter-{ix}"),
                    label,
                    shown == Some(c),
                    geo,
                    theme,
                    cx,
                    Box::new(move |this, _, cx| {
                        let mut options = this.options.clone();
                        options.csv.delimiter = Some(c);
                        this.set_options(options, cx);
                    }),
                ));
            }
            out.push(delimiters.into_any_element());
            let mut quotes = self.line("Quote", geo, theme);
            for (ix, quote) in Quote::ALL.into_iter().enumerate() {
                quotes = quotes.child(self.chip(
                    format!("import-quote-{ix}"),
                    quote.label(),
                    self.options.csv.quote == quote,
                    geo,
                    theme,
                    cx,
                    Box::new(move |this, _, cx| {
                        let mut options = this.options.clone();
                        options.csv.quote = quote;
                        this.set_options(options, cx);
                    }),
                ));
            }
            out.push(quotes.into_any_element());
        }
        let header = self.has_header;
        out.push(
            self.line("Header", geo, theme)
                .child(self.chip(
                    "import-header",
                    "First row is the columns' names",
                    header,
                    geo,
                    theme,
                    cx,
                    Box::new(move |this, _, cx| {
                        let mut options = this.options.clone();
                        match this.format {
                            Format::Csv => options.csv.header = Some(!header),
                            _ => options.header = Some(!header),
                        }
                        this.set_options(options, cx);
                    }),
                ))
                .into_any_element(),
        );
        out
    }

    fn target_section(&self, geo: Geo, theme: &Theme, cx: &Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = vec![self.title("Target", geo, theme).into_any_element()];
        let info = self.info(cx);
        let connection = info
            .as_ref()
            .map(|i| format!("{} ▾", i.name))
            .unwrap_or_else(|| "Choose… ▾".into());
        let mut row = self.line("Connection", geo, theme).child(self.chip(
            "import-connection",
            connection,
            false,
            geo,
            theme,
            cx,
            Box::new(|this, at, cx| this.connection_menu(at, cx)),
        ));
        if let Some(info) = &info {
            match &info.state {
                ConnectionState::Connected => {}
                ConnectionState::Connecting => {
                    row = row.child(div().text_color(theme.text_tertiary).child("Connecting…"))
                }
                _ => {
                    row = row.child(self.chip(
                        "import-connect",
                        "Connect",
                        false,
                        geo,
                        theme,
                        cx,
                        Box::new(|this, _, cx| {
                            if let Some(id) = this.connection.clone() {
                                this.store.update(cx, |s, cx| s.connect(&id, cx));
                            }
                        }),
                    ))
                }
            }
        }
        out.push(row.into_any_element());
        if self.connection.is_some() {
            let schema = self
                .schema
                .clone()
                .map(|s| format!("{s} ▾"))
                .unwrap_or_else(|| "Choose… ▾".into());
            out.push(
                self.line("Schema", geo, theme)
                    .child(self.chip(
                        "import-schema",
                        schema,
                        false,
                        geo,
                        theme,
                        cx,
                        Box::new(|this, at, cx| this.schema_menu(at, cx)),
                    ))
                    .into_any_element(),
            );
            let table = match &self.target {
                Target::Existing(name) => format!("{name} ▾"),
                Target::New => "New table ▾".into(),
            };
            out.push(
                self.line("Table", geo, theme)
                    .child(self.chip(
                        "import-table",
                        table,
                        false,
                        geo,
                        theme,
                        cx,
                        Box::new(|this, at, cx| this.table_menu(at, cx)),
                    ))
                    .into_any_element(),
            );
            if self.target == Target::New {
                out.push(
                    self.line("Name", geo, theme)
                        .child(self.field(&self.new_name, geo, theme))
                        .into_any_element(),
                );
            }
        }
        out
    }

    fn columns_section(
        &self,
        geo: Geo,
        theme: &Theme,
        cx: &Context<Self>,
    ) -> Vec<gpui::AnyElement> {
        if self.columns.is_empty() {
            return Vec::new();
        }
        let mut out = vec![self.title("Columns", geo, theme).into_any_element()];
        for (ix, (column, mapped)) in self.columns.iter().zip(&self.map).enumerate() {
            let kind = self
                .kinds
                .get(ix)
                .map(|k| k.name().to_lowercase())
                .unwrap_or_default();
            let source = div()
                .flex_shrink_0()
                .w(px(geo.label * 1.4))
                .overflow_hidden()
                .whitespace_nowrap()
                .child(
                    div()
                        .flex()
                        .gap(px(geo.pad / 3.))
                        .child(SharedString::from(column.name.clone()))
                        .child(
                            div()
                                .text_color(theme.text_tertiary)
                                .child(SharedString::from(kind)),
                        ),
                );
            let arrow = div()
                .flex_shrink_0()
                .text_color(theme.text_tertiary)
                .child("→");
            let row = div()
                .flex()
                .items_center()
                .gap(px(geo.pad / 2.))
                .min_h(px(geo.row))
                .child(source)
                .child(arrow);
            let row = match self.target {
                Target::Existing(_) => {
                    let label = match &mapped.target {
                        Some(t) => format!("{t} ▾"),
                        None => "Skip ▾".into(),
                    };
                    row.child(self.chip(
                        format!("import-target-{ix}"),
                        label,
                        false,
                        geo,
                        theme,
                        cx,
                        Box::new(move |this, at, cx| this.target_menu(ix, at, cx)),
                    ))
                }
                Target::New => {
                    let include = mapped.include;
                    let row = row.child(self.chip(
                        format!("import-include-{ix}"),
                        if include { "✓" } else { " " },
                        include,
                        geo,
                        theme,
                        cx,
                        Box::new(move |this, _, cx| {
                            if let Some(m) = this.map.get_mut(ix) {
                                m.include = !m.include;
                            }
                            this.outcome = None;
                            cx.notify();
                        }),
                    ));
                    match include {
                        true => row
                            .child(self.field(&mapped.name, geo, theme))
                            .child(self.chip(
                                format!("import-type-{ix}"),
                                format!("{} ▾", mapped.type_name),
                                false,
                                geo,
                                theme,
                                cx,
                                Box::new(move |this, at, cx| this.type_menu(ix, at, cx)),
                            )),
                        false => row.child(div().text_color(theme.text_tertiary).child("skipped")),
                    }
                }
            };
            out.push(row.into_any_element());
        }
        out
    }

    fn end_section(&self, geo: Geo, theme: &Theme, cx: &Context<Self>) -> Vec<gpui::AnyElement> {
        let mut out = Vec::new();
        let problems = self.problems(cx);
        for problem in &problems {
            out.push(
                div()
                    .mt(px(geo.pad / 3.))
                    .text_color(theme.text_dangerous)
                    .child(SharedString::from(problem.clone()))
                    .into_any_element(),
            );
        }
        let mut row = div()
            .mt(px(geo.gap))
            .flex()
            .items_center()
            .gap(px(geo.pad / 2.))
            .min_h(px(geo.row));
        match &self.running {
            Some(running) => {
                row = row
                    .child(self.chip(
                        "import-cancel",
                        "Cancel",
                        false,
                        geo,
                        theme,
                        cx,
                        Box::new(|this, _, cx| this.cancel(cx)),
                    ))
                    .child(
                        div()
                            .text_color(theme.text_secondary)
                            .child(SharedString::from(format!(
                                "{} of {} rows",
                                weep_db::grid::thousands(running.rows),
                                weep_db::grid::thousands(self.rows)
                            ))),
                    );
            }
            None => {
                let ready = problems.is_empty()
                    && !self.columns.is_empty()
                    && self.inspecting.is_none()
                    && self
                        .info(cx)
                        .is_some_and(|i| i.state == ConnectionState::Connected);
                let entity = cx.entity().downgrade();
                let (bg, fg) = match ready {
                    true => (theme.button_primary_bg, theme.button_primary_text),
                    false => (
                        theme.button_secondary_bg,
                        theme.button_secondary_text_disabled,
                    ),
                };
                let button = div()
                    .id("import-start")
                    .flex_shrink_0()
                    .h(px(if geo.tui { geo.row } else { geo.row - 2. }))
                    .px(px(if geo.tui { geo.char_w } else { geo.pad }))
                    .flex()
                    .items_center()
                    .bg(bg)
                    .text_color(fg)
                    .when(!geo.tui, |d| d.rounded(px(4.)))
                    .when(ready, |d| {
                        d.cursor_pointer().on_click(move |_, _, cx| {
                            let _ = entity.update(cx, |this, cx| this.start(cx));
                        })
                    })
                    .child("Import");
                row = row.child(button);
                if ready {
                    row = row.child(div().text_color(theme.text_tertiary).child(
                        SharedString::from(format!(
                            "{} rows, in one transaction",
                            weep_db::grid::thousands(self.rows)
                        )),
                    ));
                }
            }
        }
        out.push(row.into_any_element());
        if let Some((ok, words)) = &self.outcome {
            let color: Hsla = match ok {
                true => theme.text_positive,
                false => theme.text_dangerous,
            };
            out.push(
                div()
                    .mt(px(geo.pad / 3.))
                    .text_color(color)
                    .child(SharedString::from(words.clone()))
                    .into_any_element(),
            );
        }
        out
    }
}

impl Render for ImportForm {
    fn render(&mut self, _: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let theme = cx.global::<Theme>().clone();
        let geo = Geo::current(cx);
        let m = *cx.global::<Metrics>();
        let entity = cx.entity().downgrade();
        let close = div()
            .id("import-close")
            .flex_shrink_0()
            .cursor_pointer()
            .text_color(theme.icon_secondary)
            .hover({
                let c = theme.text_primary;
                move |s| s.text_color(c)
            })
            .on_click(move |_, _, cx| {
                let _ = entity.update(cx, |this, cx| {
                    if this.running.is_none() {
                        cx.emit(ImportFormEvent::Close);
                    }
                });
            })
            .child(match geo.tui {
                true => div().child("×").into_any_element(),
                false => {
                    crate::assets::icon("expui/general/close", m.icon_size, theme.icon_secondary)
                        .into_any_element()
                }
            });
        let head = div()
            .flex()
            .items_center()
            .h(px(geo.row))
            .child(
                div()
                    .flex_1()
                    .text_color(theme.text_primary)
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .child("Import into a Table"),
            )
            .child(close);
        let body = div()
            .id("import-form-body")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.scroll)
            .px(px(geo.pad))
            .pb(px(geo.pad))
            .children(self.source_section(geo, &theme, cx))
            .children(self.target_section(geo, &theme, cx))
            .children(self.columns_section(geo, &theme, cx))
            .children(self.end_section(geo, &theme, cx));
        let width = match geo.tui {
            true => geo.char_w * 48.,
            false => IMPORT_FORM_WIDTH * m.zoom,
        };
        div()
            .id("import-form")
            .key_context("ImportForm")
            .track_focus(&self.focus_handle)
            .flex_shrink_0()
            .w(px(width))
            .h_full()
            .flex()
            .flex_col()
            .border_l_1()
            .border_color(theme.separator)
            .bg(theme.background_primary)
            .text_color(theme.text_primary)
            .when(!geo.tui, |d| d.text_size(px(m.ui_font_size)))
            .child(div().px(px(geo.pad)).child(head))
            .child(body)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_names_its_table() {
        let name = |p: &str| table_name_for(std::path::Path::new(p));
        assert_eq!(name("/d/orders.csv"), "orders");
        assert_eq!(name("/d/my orders-2024.parquet"), "my_orders_2024");
        assert_eq!(name("/d/2024.xlsx"), "t_2024");
        assert_eq!(name("/d/.csv"), "_csv");
    }

    #[test]
    fn the_default_schema_is_the_current_one() {
        let schema = |name: &str, current: bool, system: bool| Schema {
            name: name.into(),
            current,
            system,
            loaded: true,
            ..Schema::default()
        };
        let catalog = Catalog {
            schemas: vec![
                schema("pg_catalog", false, true),
                schema("audit", false, false),
                schema("public", true, false),
            ],
        };
        assert_eq!(default_schema(&catalog), Some("public".into()));
        let catalog = Catalog {
            schemas: vec![
                schema("pg_catalog", false, true),
                schema("audit", false, false),
            ],
        };
        assert_eq!(default_schema(&catalog), Some("audit".into()));
        assert_eq!(default_schema(&Catalog::default()), None);
    }
}
