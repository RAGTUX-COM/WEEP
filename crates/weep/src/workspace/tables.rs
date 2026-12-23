//! A data file shown as a table in its editor's tab (the databases pack,
//! step 6, and the revisit's step 13), the export of a data grid's cells to
//! a file, and a file's import into a table of a connection.
//!
//! A CSV or TSV file opens as text, as any file does. Under the status
//! badge at the tab's top right sits a button (the place and the box of the
//! Markdown layout button, `workspace/markdown.rs`): a click, or
//! `weep/csv/toggle-table`, shows the file as a table in the text's place
//! (`data_grid.rs`), and again shows the text. The table is made on the
//! first show and dropped with its editor. It reads the document, not the
//! disk, so it shows unsaved text, and it is read again (off the main
//! thread, `weep_db::csv`) when the text changes while it shows. While the
//! table shows, the text takes no keys (the focus goes to the grid) and
//! the find bar does nothing, as with a Markdown file's "Show Preview
//! Only". `weep/csv/toggle-header` says whether the first row holds the
//! columns' names when the guess is wrong. The tui skin has no button; the
//! action does it.
//!
//! A Parquet file and a spreadsheet (step 13) are no text: their document
//! is never read (it is made as a file too big to read is) and the tab
//! shows the table alone, read from the disk a page at a time
//! (`weep_db::datafile`). So does a CSV file past
//! `localBigFileMinimumThreshold`, which has no text to show. A
//! spreadsheet's sheets are a row of choices above the grid, one shown at
//! a time.
//!
//! Export (`weep/grid/export`, the footer's button) is a menu of formats on
//! any grid: CSV, TSV, JSON, Markdown, SQL `INSERT`s (`weep_db::export`).
//! The grid hands over the text and a name, the prompt under the toolbar
//! asks for the file (no file dialog), and the text is written there. A
//! file's table exports every row of the file, not only the page (written
//! off the main thread, a row at a time), unless cells are selected. A file
//! that exists is not written over: the prompt stays and says so.
//!
//! Import (`weep/csv/import` from the Files tree or a file's tab,
//! `weep/database/import-data` from a table or schema in the Database tool,
//! which asks for the file in the prompt): the file's tab shows its table
//! with the import form at its right (`import_form.rs`); the form's
//! reading of the file (delimiter, quote, header, sheet) is the table's.

use super::*;
use crate::data_grid::{DataGrid, ExportText, GridEvent};
use crate::database_store::ConnectionId;
use crate::import_form::{ImportForm, ImportFormEvent};
use crate::menu::MenuEntry;
use gpui::{AnyElement, Task};
use std::collections::HashMap;
use std::io::Write as _;
use weep_db::csv::{self, Csv};
use weep_db::datafile::{self, Format, Source};
use weep_db::export::Format as ExportFormat;

struct Table {
    view: Entity<DataGrid>,
    document: Entity<Document>,
    path: Option<PathBuf>,
    /// The table is all the tab shows, read from the disk.
    file: bool,
    shown: bool,
    /// How the file is read: the user's say on the delimiter, quote,
    /// header and sheet, kept across reads.
    options: datafile::Options,
    /// A CSV file's text: its bytes, their version in the buffer, and what
    /// the read found.
    bytes: Arc<Vec<u8>>,
    version: Option<u64>,
    csv: Option<Csv>,
    reading: Option<Task<()>>,
    /// A file read from the disk.
    source: Option<Arc<Source>>,
    error: Option<String>,
    loading: Option<Task<()>>,
    import: Option<Entity<ImportForm>>,
}

/// What an export waits to write while the prompt asks where.
enum Pending {
    Text(String),
    /// Every row of a file's table.
    Whole {
        source: Arc<Source>,
        export: ExportText,
    },
}

/// Per editor (by entity): its table. And what an export waits to write,
/// and the target an import from the Database tool waits for its file.
#[derive(Default)]
pub(super) struct Tables {
    views: HashMap<EntityId, Table>,
    export: Option<Pending>,
    import_target: Option<(ConnectionId, Option<String>, Option<String>)>,
    writing: Option<Task<()>>,
}

/// What an export's prompt may say under its field.
pub(super) const EXPORT_NO_NAME: &str = "Enter a file name";
pub(super) const EXPORT_EXISTS: &str = "File exists";
pub(super) const EXPORT_FOLDER: &str = "A folder has this name";
/// What an import's prompt may say under its field.
pub(super) const IMPORT_NOT_FOUND: &str = "No such file";
pub(super) const IMPORT_NOT_TABLE: &str = "Not a CSV, TSV, Parquet or spreadsheet file";

/// The prompt's title for an export in `format`.
pub(super) fn export_title(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Csv => "Export to CSV",
        ExportFormat::Tsv => "Export to TSV",
        ExportFormat::Json => "Export to JSON",
        ExportFormat::Markdown => "Export to Markdown",
        ExportFormat::SqlInserts => "Export to SQL INSERT Statements",
    }
}

/// The file an export's entered `text` names: relative to `base`, `~` the
/// home folder, `extension` added to a name with none. Not a file that is
/// there already, whatever it is.
pub(super) fn export_target(
    text: &str,
    base: &Path,
    home: Option<&Path>,
    extension: &str,
    exists: impl Fn(&Path) -> Option<bool>,
) -> Result<PathBuf, &'static str> {
    let trimmed = text.trim();
    if trimmed.is_empty() || trimmed.ends_with(['/', std::path::MAIN_SEPARATOR]) {
        return Err(EXPORT_NO_NAME);
    }
    let mut path = crate::open_path::resolve(trimmed, base, home).ok_or(EXPORT_NO_NAME)?;
    if path.file_name().is_none() {
        return Err(EXPORT_NO_NAME);
    }
    match exists(&path) {
        Some(true) => return Err(EXPORT_FOLDER),
        Some(false) => return Err(EXPORT_EXISTS),
        None => {}
    }
    if path.extension().is_none() {
        path.set_extension(extension);
        if exists(&path).is_some() {
            return Err(EXPORT_EXISTS);
        }
    }
    Ok(path)
}

/// The file an import's entered `text` names: one that is there and is a
/// table file.
pub(super) fn import_source(
    text: &str,
    base: &Path,
    home: Option<&Path>,
    is_file: impl Fn(&Path) -> bool,
) -> Result<PathBuf, &'static str> {
    let path = crate::open_path::resolve(text, base, home).ok_or(IMPORT_NOT_FOUND)?;
    if !is_file(&path) {
        return Err(IMPORT_NOT_FOUND);
    }
    if Format::of(&path).is_none() {
        return Err(IMPORT_NOT_TABLE);
    }
    Ok(path)
}

/// Whether something is at `path`: a folder (true) or anything else.
fn on_disk(path: &Path) -> Option<bool> {
    std::fs::symlink_metadata(path).ok().map(|m| m.is_dir())
}

/// The action id of an export format's menu row.
fn export_action(format: ExportFormat) -> &'static str {
    match format {
        ExportFormat::Csv => "weep/grid/export-csv",
        ExportFormat::Tsv => "weep/grid/export-tsv",
        ExportFormat::Json => "weep/grid/export-json",
        ExportFormat::Markdown => "weep/grid/export-markdown",
        ExportFormat::SqlInserts => "weep/grid/export-sql-inserts",
    }
}

/// Whether a document of `path` is never read as text but shown as a table
/// read from the disk: a Parquet file or a spreadsheet, or a CSV file too
/// big to be read (`too_big`).
pub(super) fn is_file_table(path: &Path, too_big: bool) -> bool {
    match Format::of(path) {
        Some(Format::Csv) => too_big,
        Some(_) => true,
        None => false,
    }
}

impl Workspace {
    /// Whether `editor` holds a file shown as a table: a CSV file's text
    /// with its button (Some(false)), or a file that is a table only
    /// (Some(true)).
    fn table_kind(editor: &Entity<EditorView>, cx: &App) -> Option<bool> {
        let view = editor.read(cx);
        let path = view.path(cx)?;
        let too_big = view.document.read(cx).too_big().is_some();
        if is_file_table(&path, too_big) {
            return Some(true);
        }
        (csv::is_table_file(&path) && !too_big).then_some(false)
    }

    fn is_table_editor(editor: &Entity<EditorView>, cx: &App) -> bool {
        Self::table_kind(editor, cx).is_some()
    }

    /// Whether `editor`'s text is out of sight behind its table.
    pub(super) fn table_hides_text(&self, editor: &Entity<EditorView>, cx: &App) -> bool {
        match Self::table_kind(editor, cx) {
            Some(true) => true,
            Some(false) => self
                .tables
                .views
                .get(&editor.entity_id())
                .is_some_and(|t| t.shown),
            None => false,
        }
    }

    /// A grid's `Export` and its menu answered: for a host that handles
    /// only its pages.
    pub(super) fn host_grid(
        &mut self,
        grid: &Entity<DataGrid>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        cx.subscribe_in(
            grid,
            window,
            |this, _, event: &GridEvent, window, cx| match event {
                GridEvent::Export(export) => this.export_grid(export.clone(), None, window, cx),
                GridEvent::ExportMenu(at) => this.grid_export_menu(*at, window, cx),
                _ => {}
            },
        )
        .detach();
    }

    /// The export formats as a menu at `at`; its rows' actions go back to
    /// the grid that has the focus.
    pub(super) fn grid_export_menu(
        &mut self,
        at: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let mut entries: Vec<MenuEntry> = ExportFormat::ALL
            .into_iter()
            .filter_map(|f| MenuEntry::labelled(format!("{}...", f.label()), export_action(f), cx))
            .collect();
        // Step 17: the same text to the clipboard, for an issue or a script.
        entries.push(MenuEntry::Separator);
        entries.extend(
            [
                ("Copy as Markdown", "weep/grid/copy-as-markdown"),
                ("Copy as SQL INSERTs", "weep/grid/copy-as-sql-inserts"),
            ]
            .into_iter()
            .filter_map(|(label, id)| MenuEntry::labelled(label, id, cx)),
        );
        let focus = window.focused(cx);
        self.open_menu(entries, at, focus, cx);
    }

    /// Asks where `export` is to be written, offering its name in the
    /// workspace's folder. `whole`: every row of a file, in place of the
    /// text.
    fn export_grid(
        &mut self,
        export: ExportText,
        whole: Option<Arc<Source>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let name = export.name.clone();
        let format = export.format;
        self.tables.export = Some(match whole {
            Some(source) if !export.part => Pending::Whole { source, export },
            _ => Pending::Text(export.text),
        });
        let base = self.root.clone();
        self.open_prompt(
            PromptKind::ExportPath {
                base,
                title: export_title(format),
                extension: format.extension(),
            },
            &name,
            Vec::new(),
            window,
            cx,
        );
    }

    /// The export prompt's Enter: writes what waits to the file `text`
    /// names, or says why not (the prompt stays open).
    pub(super) fn export_entered(
        &mut self,
        base: &Path,
        extension: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let home = crate::open_path::home();
        let path = export_target(text, base, home.as_deref(), extension, on_disk)?;
        let Some(pending) = self.tables.export.take() else {
            return Ok(());
        };
        if let Some(parent) = path.parent() {
            let _ = std::fs::create_dir_all(parent);
        }
        match pending {
            Pending::Text(text) => {
                if let Err(e) = std::fs::write(&path, &text) {
                    self.tables.export = Some(Pending::Text(text));
                    return Err(format!("Cannot write the file: {e}"));
                }
                self.files_changed(cx);
                self.notify(
                    Level::Info,
                    "Exported",
                    Some(path.display().to_string()),
                    cx,
                );
            }
            Pending::Whole { source, export } => self.export_whole(source, export, path, cx),
        }
        Ok(())
    }

    /// Every row of a file into `path`, off the main thread.
    fn export_whole(
        &mut self,
        source: Arc<Source>,
        export: ExportText,
        path: PathBuf,
        cx: &mut Context<Self>,
    ) {
        let target = path.clone();
        let work = cx.background_spawn(async move {
            let file = std::fs::File::create(&target).map_err(|e| e.to_string())?;
            let mut out = std::io::BufWriter::new(file);
            let mut writer = weep_db::export::Writer::new(
                export.format,
                &source.columns(),
                export.table.clone(),
                &export.dialect,
            );
            let mut chunk = String::new();
            writer.head(&mut chunk);
            let mut failed = None;
            source
                .each_row(|row| {
                    writer.row(&row, &mut chunk);
                    if chunk.len() > 64 * 1024 {
                        if let Err(e) = out.write_all(chunk.as_bytes()) {
                            failed = Some(e.to_string());
                            return false;
                        }
                        chunk.clear();
                    }
                    true
                })
                .map_err(|e| e.to_string())?;
            if let Some(e) = failed {
                return Err(e);
            }
            writer.tail(&mut chunk);
            out.write_all(chunk.as_bytes())
                .and_then(|_| out.flush())
                .map_err(|e| e.to_string())?;
            Ok(writer.rows())
        });
        self.tables.writing = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.tables.writing = None;
                this.files_changed(cx);
                match result {
                    Ok(rows) => this.notify(
                        Level::Info,
                        format!("Exported {} rows", weep_db::grid::thousands(rows)),
                        Some(path.display().to_string()),
                        cx,
                    ),
                    Err(e) => {
                        this.notify_error("Cannot export", format!("{}: {e}", path.display()), cx)
                    }
                }
            })
            .ok();
        }));
    }

    fn add_table(
        &mut self,
        editor: &Entity<EditorView>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let id = editor.entity_id();
        if self.tables.views.contains_key(&id) {
            return;
        }
        let Some(file) = Self::table_kind(editor, cx) else {
            return;
        };
        let view = cx.new(DataGrid::new);
        let document = editor.read(cx).document.clone();
        let path = editor.read(cx).path(cx);
        if let Some(path) = &path {
            let stem = crate::import_form::table_name_for(path);
            view.update(cx, |grid, _| {
                grid.set_export_name(format!("{stem}-export"));
                grid.set_insert_table(Some((None, stem)));
            });
        }
        cx.subscribe_in(
            &view,
            window,
            move |this, _, event: &GridEvent, window, cx| match event {
                GridEvent::Page(request) => {
                    let Some(table) = this.tables.views.get(&id) else {
                        return;
                    };
                    let pages = match (&table.csv, &table.source) {
                        (_, Some(source)) if table.file => source.pages(),
                        (Some(csv), _) => csv.pages(),
                        _ => return,
                    };
                    let page = table.view.read(cx).page();
                    if let Some(to) = request.target(page, Some(pages - 1)) {
                        this.show_table_page(id, to, cx);
                    }
                }
                GridEvent::Export(export) => {
                    let whole = this
                        .tables
                        .views
                        .get(&id)
                        .filter(|t| t.file)
                        .and_then(|t| t.source.clone());
                    this.export_grid(export.clone(), whole, window, cx)
                }
                GridEvent::ExportMenu(at) => this.grid_export_menu(*at, window, cx),
                // A file's table is read-only: no edit is pending.
                GridEvent::Pending(_) | GridEvent::Submit(_) | GridEvent::DiscardFor(_) => {}
            },
        )
        .detach();
        if !file {
            cx.observe(&document, move |this, _, cx| this.read_table(id, cx))
                .detach();
        }
        cx.observe_release(editor, move |this, _, _| {
            this.tables.views.remove(&id);
        })
        .detach();
        let options = path
            .as_deref()
            .map(datafile::Options::for_path)
            .unwrap_or_default();
        self.tables.views.insert(
            id,
            Table {
                view,
                document,
                path,
                file,
                shown: file,
                options,
                bytes: Arc::default(),
                version: None,
                csv: None,
                reading: None,
                source: None,
                error: None,
                loading: None,
                import: None,
            },
        );
        if file {
            self.load_file_table(id, cx);
        }
    }

    /// Opens a file's table from the disk off the main thread, then shows
    /// the page it was on.
    fn load_file_table(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(table) = self.tables.views.get_mut(&id) else {
            return;
        };
        let Some(path) = table.path.clone() else {
            return;
        };
        let options = table.options.clone();
        let work = cx.background_spawn(async move { Source::open(&path, &options) });
        table.loading = Some(cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                let Some(table) = this.tables.views.get_mut(&id) else {
                    return;
                };
                table.loading = None;
                match result {
                    Ok(source) => {
                        table.error = None;
                        let page = table.view.read(cx).page().min(source.pages() - 1);
                        table.source = Some(Arc::new(source));
                        this.show_table_page(id, page, cx);
                    }
                    Err(e) => {
                        table.error = Some(e.to_string());
                        table.source = None;
                        cx.notify();
                    }
                }
            })
            .ok();
        }));
    }

    /// Reads the document again off the main thread when its text changed
    /// since the last read and the table shows; one read at a time, the
    /// newest text next.
    fn read_table(&mut self, id: EntityId, cx: &mut Context<Self>) {
        let Some(table) = self.tables.views.get_mut(&id) else {
            return;
        };
        if table.file {
            return;
        }
        let doc = table.document.read(cx);
        let version = doc.buffer.version();
        if !table.shown || table.reading.is_some() || table.version == Some(version) {
            return;
        }
        // A rope's clone shares its text: the string is made off the thread.
        let rope = doc.buffer.rope().clone();
        let options = table.options.csv;
        let work = cx.background_spawn(async move {
            let bytes = rope.to_string().into_bytes();
            let csv = Csv::scan(&bytes, options);
            (bytes, csv)
        });
        table.reading = Some(cx.spawn(async move |this, cx| {
            let (bytes, csv) = work.await;
            this.update(cx, |this, cx| {
                let Some(table) = this.tables.views.get_mut(&id) else {
                    return;
                };
                table.reading = None;
                table.version = Some(version);
                table.bytes = Arc::new(bytes);
                let page = table.view.read(cx).page().min(csv.pages() - 1);
                table.csv = Some(csv);
                this.show_table_page(id, page, cx);
                this.read_table(id, cx);
            })
            .ok();
        }));
    }

    fn show_table_page(&mut self, id: EntityId, page: usize, cx: &mut Context<Self>) {
        let Some(table) = self.tables.views.get_mut(&id) else {
            return;
        };
        if table.file {
            let Some(source) = table.source.clone() else {
                return;
            };
            let total = source.rows();
            let work = cx.background_spawn(async move { source.page(page) });
            table.loading = Some(cx.spawn(async move |this, cx| {
                let result = work.await;
                this.update(cx, |this, cx| {
                    let Some(table) = this.tables.views.get_mut(&id) else {
                        return;
                    };
                    table.loading = None;
                    match result {
                        Ok(result) => table
                            .view
                            .update(cx, |grid, cx| grid.set_page(result, page, Some(total), cx)),
                        Err(e) => table.error = Some(e.to_string()),
                    }
                    cx.notify();
                })
                .ok();
            }));
            return;
        }
        let Some(csv) = &table.csv else { return };
        let result = csv.page(page, &table.bytes);
        let total = Some(csv.rows());
        table
            .view
            .update(cx, |grid, cx| grid.set_page(result, page, total, cx));
        cx.notify();
    }

    /// The file is read with other options (the header, a sheet, the
    /// import form's delimiter and quote): its table, and its form, again.
    fn set_table_options(
        &mut self,
        id: EntityId,
        options: datafile::Options,
        cx: &mut Context<Self>,
    ) {
        let Some(table) = self.tables.views.get_mut(&id) else {
            return;
        };
        table.options = options.clone();
        if let Some(form) = &table.import {
            form.update(cx, |form, cx| form.set_source(options, cx));
        }
        if table.file {
            self.load_file_table(id, cx);
        } else {
            table.version = None;
            self.read_table(id, cx);
        }
        cx.notify();
    }

    /// The active editor when it holds a table file and it, or its table,
    /// has the focus.
    fn focused_table_editor(&self, window: &Window, cx: &App) -> Option<Entity<EditorView>> {
        self.active_editor().cloned().filter(|e| {
            Self::is_table_editor(e, cx)
                && (e.focus_handle(cx).contains_focused(window, cx)
                    || self.tables.views.get(&e.entity_id()).is_some_and(|t| {
                        t.view.focus_handle(cx).contains_focused(window, cx)
                            || t.import
                                .as_ref()
                                .is_some_and(|f| f.focus_handle(cx).contains_focused(window, cx))
                    }))
        })
    }

    /// `weep/csv/toggle-table`: the active CSV file as a table, or as text
    /// again. A file that is a table only stays one.
    fn toggle_table(&mut self, _: &CsvToggleTable, window: &mut Window, cx: &mut Context<Self>) {
        let Some(editor) = self.focused_table_editor(window, cx) else {
            cx.propagate();
            return;
        };
        if Self::table_kind(&editor, cx) == Some(true) {
            return;
        }
        let shown = self.table_hides_text(&editor, cx);
        self.set_table(&editor, !shown, window, cx);
    }

    fn set_table(
        &mut self,
        editor: &Entity<EditorView>,
        shown: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.add_table(editor, window, cx);
        let id = editor.entity_id();
        let Some(table) = self.tables.views.get_mut(&id) else {
            return;
        };
        table.shown = shown || table.file;
        if table.shown {
            table.view.read(cx).focus_handle(cx).focus(window, cx);
            self.read_table(id, cx);
        } else {
            // The import form goes with the table.
            table.import = None;
            editor.read(cx).focus_handle(cx).focus(window, cx);
        }
        cx.notify();
    }

    /// `weep/csv/toggle-header`: the shown table's first row as the
    /// columns' names, or as a row.
    fn toggle_table_header(
        &mut self,
        _: &CsvToggleHeader,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let editor = self
            .focused_table_editor(window, cx)
            .filter(|e| self.table_hides_text(e, cx));
        let Some(editor) = editor else {
            cx.propagate();
            return;
        };
        let id = editor.entity_id();
        let Some(table) = self.tables.views.get_mut(&id) else {
            return;
        };
        let mut options = table.options.clone();
        match (table.file, &mut table.csv, &table.source) {
            (false, Some(csv), _) => {
                let header = !csv.has_header();
                csv.set_header(header);
                options.csv.header = Some(header);
                table.options = options.clone();
                if let Some(form) = &table.import {
                    form.update(cx, |form, cx| form.set_source(options, cx));
                }
                self.show_table_page(id, 0, cx);
                return;
            }
            (true, _, Some(source)) => {
                let header = !source.has_header();
                match source.format() {
                    Format::Csv => options.csv.header = Some(header),
                    _ => options.header = Some(header),
                }
            }
            _ => return,
        }
        self.set_table_options(id, options, cx);
    }

    /// Makes the table of every tab that shows a file as a table only, and
    /// keeps keys from text behind a table: a hidden editor that gets the
    /// focus (a tab switched to, a prompt closed) hands it to its grid.
    pub(super) fn keep_focus_off_table_text(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let missing: Vec<Entity<EditorView>> = self
            .every_tab()
            .filter_map(|t| t.editor())
            .filter(|e| {
                !self.tables.views.contains_key(&e.entity_id())
                    && Self::table_kind(e, cx) == Some(true)
            })
            .cloned()
            .collect();
        for editor in missing {
            self.add_table(&editor, window, cx);
        }
        for (id, table) in &self.tables.views {
            if !table.shown {
                continue;
            }
            let editor = self
                .every_tab()
                .filter_map(|t| t.editor())
                .find(|e| e.entity_id() == *id);
            let Some(editor) = editor else { continue };
            if self.table_hides_text(editor, cx)
                && editor.read(cx).focus_handle(cx).is_focused(window)
            {
                let grid = table.view.read(cx).focus_handle(cx);
                window.defer(cx, move |window, cx| grid.focus(window, cx));
            }
        }
    }

    /// A table file's tab: `text` (the editor with its find bar), or the
    /// table in its place (with its sheets above and the import form at its
    /// right), and the button that switches. Any other file's is `text` as
    /// it came.
    pub(super) fn editor_or_table(
        &self,
        editor: &Entity<EditorView>,
        text: AnyElement,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let Some(file) = Self::table_kind(editor, cx) else {
            return text;
        };
        let id = editor.entity_id();
        let table = self.tables.views.get(&id).filter(|t| t.shown);
        let tui = crate::skin::Skin::current(cx) == crate::skin::Skin::Tui;
        let button =
            (!tui && !file).then(|| self.table_button(editor, table.is_some(), theme, m, cx));
        let body = match table {
            Some(table) => self.table_body(id, table, theme, m, tui, cx),
            None if file => div()
                .size_full()
                .p(px(12.))
                .text_color(theme.text_tertiary)
                .child("Reading…")
                .into_any_element(),
            None => text,
        };
        div()
            .relative()
            .size_full()
            .child(body)
            .children(button)
            .into_any_element()
    }

    fn table_body(
        &self,
        id: EntityId,
        table: &Table,
        theme: &Theme,
        m: &Metrics,
        tui: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let grid: AnyElement = match &table.error {
            Some(error) => div()
                .size_full()
                .p(px(12.))
                .text_color(theme.text_dangerous)
                .child(SharedString::from(error.clone()))
                .into_any_element(),
            None => table.view.clone().into_any_element(),
        };
        let sheets = table
            .source
            .as_ref()
            .filter(|s| s.sheets().len() > 1)
            .map(|source| self.sheet_row(id, source, theme, m, tui, cx));
        let left = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .flex()
            .flex_col()
            .children(sheets)
            .child(div().flex_1().min_h_0().child(grid));
        div()
            .size_full()
            .flex()
            .child(left)
            .children(table.import.clone())
            .into_any_element()
    }

    /// A spreadsheet's sheets, the shown one marked; a click shows another.
    fn sheet_row(
        &self,
        id: EntityId,
        source: &Source,
        theme: &Theme,
        m: &Metrics,
        tui: bool,
        cx: &Context<Self>,
    ) -> AnyElement {
        let shown = source.sheet().unwrap_or_default().to_string();
        let workspace = cx.entity().downgrade();
        let cell = crate::skin::Cell::current(cx);
        let height = match tui {
            true => cell.h,
            false => crate::data_grid::GRID_FOOTER_HEIGHT * m.zoom,
        };
        let mut row = div()
            .flex_shrink_0()
            .h(px(height))
            .flex()
            .items_center()
            .gap(px(if tui { cell.w } else { 4. * m.zoom }))
            .px(px(if tui { cell.w } else { 8. * m.zoom }))
            .border_b(px(m.zoom.max(1.)))
            .border_color(theme.separator)
            .overflow_hidden();
        for (ix, sheet) in source.sheets().iter().enumerate() {
            let on = *sheet == shown;
            let name = sheet.clone();
            let workspace = workspace.clone();
            let label = match tui {
                true => SharedString::from(format!("[{sheet}]")),
                false => SharedString::from(sheet.clone()),
            };
            row = row.child(
                div()
                    .id(ElementId::NamedInteger("sheet".into(), ix as u64))
                    .flex_shrink_0()
                    .px(px(if tui { 0. } else { 8. * m.zoom }))
                    .when(!tui, |d| d.rounded(px(m.md_layout_radius)))
                    .text_color(if on {
                        theme.text_primary
                    } else {
                        theme.text_secondary
                    })
                    .when(on, |d| d.bg(theme.tab_bg_selected))
                    .cursor_pointer()
                    .hover({
                        let c = theme.ghost_hovered;
                        move |s| s.bg(c)
                    })
                    .on_click(move |_, _, cx| {
                        let _ = workspace.update(cx, |this, cx| {
                            let Some(table) = this.tables.views.get(&id) else {
                                return;
                            };
                            let mut options = table.options.clone();
                            options.sheet = Some(name.clone());
                            // Each sheet's header is guessed again.
                            options.header = None;
                            table.view.update(cx, |g, cx| {
                                g.set_page(weep_db::ResultSet::default(), 0, Some(0), cx)
                            });
                            this.set_table_options(id, options, cx);
                        });
                    })
                    .child(label),
            );
        }
        row.into_any_element()
    }

    /// The button at the tab's top right: the table's icon over the text,
    /// the text's over the table (there it lies on the header row's end).
    fn table_button(
        &self,
        editor: &Entity<EditorView>,
        shown: bool,
        theme: &Theme,
        m: &Metrics,
        cx: &Context<Self>,
    ) -> AnyElement {
        let id = editor.entity_id();
        let (title, icon_path) = match shown {
            true => ("Show as Text", "weep/file-text"),
            false => ("Show as Table", "weep/table"),
        };
        let chord = crate::keymap::hint_for(cx, "weep/csv/toggle-table");
        let (top, height) = match shown {
            true => (px(0.), px(m.md_layout_cell)),
            false => (
                editor.read(cx).status_top() + px(m.md_layout_top),
                px(m.md_layout_button),
            ),
        };
        let (idle, lit) = (theme.text_tertiary, theme.text_primary);
        let workspace = cx.entity();
        let editor = editor.clone();
        let group = SharedString::from("csv-table-button");
        // Beside the import form, the button stays at the grid's corner.
        let right = match self.tables.views.get(&id).and_then(|t| t.import.as_ref()) {
            Some(_) if shown => m.md_layout_right + crate::import_form::IMPORT_FORM_WIDTH * m.zoom,
            _ => m.md_layout_right,
        };
        div()
            .id(ElementId::NamedInteger("csv-table".into(), id.as_u64()))
            .group(group.clone())
            .absolute()
            .top(top)
            .right(px(right))
            .w(px(m.md_layout_cell + 2. * m.md_layout_pad))
            .h(height)
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(m.md_layout_radius))
            .bg(theme.island_background)
            .cursor_pointer()
            // A click on the button stays its own: the text under it keeps
            // its caret, the grid its selection.
            .occlude()
            .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
            .child(
                gpui::svg()
                    .path(SharedString::from(format!("icons/{icon_path}.svg")))
                    .size(px(m.icon_size))
                    .text_color(idle)
                    .group_hover(group, move |s| s.text_color(lit)),
            )
            .map(|d| match chord {
                Some(chord) => d.tooltip(Tooltip::with_shortcut(title, chord)),
                None => d.tooltip(Tooltip::text(title)),
            })
            .on_click(move |_, window, cx| {
                workspace.update(cx, |this, cx| {
                    let shown = this.table_hides_text(&editor, cx);
                    this.set_table(&editor, !shown, window, cx);
                });
            })
            .into_any_element()
    }

    // ---- import --------------------------------------------------------------------

    /// Opens `path` with its table shown and the import form beside it,
    /// aimed at `target` (connection, schema key, table) when given.
    pub(super) fn open_import(
        &mut self,
        path: PathBuf,
        target: Option<(ConnectionId, Option<String>, Option<String>)>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.open_path(path.clone(), false, cx);
        let Some(editor) = self
            .active_editor()
            .cloned()
            .filter(|e| e.read(cx).path(cx).as_deref() == Some(path.as_path()))
        else {
            return;
        };
        self.set_table(&editor, true, window, cx);
        let id = editor.entity_id();
        let store = self.databases.store.clone();
        let Some(table) = self.tables.views.get_mut(&id) else {
            return;
        };
        if table
            .import
            .as_ref()
            .is_some_and(|f| f.read(cx).is_running())
        {
            return;
        }
        let options = table.options.clone();
        let document = editor.read(cx).document.clone();
        let form = cx.new(|cx| {
            let mut form = ImportForm::new(store, path, options, target, cx);
            form.watch_document(document, cx);
            form
        });
        cx.subscribe_in(
            &form,
            window,
            move |this, form, event: &ImportFormEvent, window, cx| match event {
                ImportFormEvent::Menu { at, entries } => {
                    let entries = std::mem::take(&mut *entries.borrow_mut());
                    let focus = Some(form.read(cx).focus_handle(cx));
                    let _ = window;
                    this.open_menu(entries, *at, focus, cx);
                }
                ImportFormEvent::Options(options) => {
                    this.set_table_options(id, options.clone(), cx);
                }
                ImportFormEvent::Close => {
                    if let Some(table) = this.tables.views.get_mut(&id) {
                        table.import = None;
                        table.view.read(cx).focus_handle(cx).focus(window, cx);
                    }
                    cx.notify();
                }
            },
        )
        .detach();
        table.import = Some(form);
        cx.notify();
    }

    /// `weep/csv/import`: the file the Files tree has selected, or the
    /// active tab's, imported into a table.
    fn import_file(&mut self, _: &CsvImport, window: &mut Window, cx: &mut Context<Self>) {
        let path = self
            .target_files(window, cx)
            .into_iter()
            .next()
            .filter(|p| p.is_file() && Format::of(p).is_some());
        match path {
            Some(path) => self.open_import(path, None, window, cx),
            None => cx.propagate(),
        }
    }

    /// The Database tool's "Import Data from File...": the file is asked
    /// for in the prompt, then imported into `table` (or a new table) of
    /// `schema`.
    pub(super) fn ask_import_file(
        &mut self,
        connection: ConnectionId,
        schema: Option<String>,
        table: Option<String>,
        cx: &mut Context<Self>,
    ) {
        self.tables.import_target = Some((connection, schema, table));
        let base = self.root.clone();
        let initial = format!("{}{}", base.display(), std::path::MAIN_SEPARATOR);
        let this = cx.entity();
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| {
                    this.open_prompt(
                        PromptKind::ImportPath { base },
                        &initial,
                        Vec::new(),
                        window,
                        cx,
                    )
                });
            });
        });
    }

    /// The import prompt's Enter: the file opens with the form, or the
    /// prompt says why not.
    pub(super) fn import_entered(
        &mut self,
        base: &Path,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let home = crate::open_path::home();
        let path = import_source(text, base, home.as_deref(), |p| p.is_file())?;
        let target = self.tables.import_target.take();
        let this = cx.entity();
        let window = self.window;
        cx.defer(move |cx| {
            let _ = window.update(cx, |_, window, cx| {
                this.update(cx, |this, cx| this.open_import(path, target, window, cx));
            });
        });
        Ok(())
    }

    /// The Files tree's menu: "Import into Database Table..." after Open In
    /// on a table file.
    pub(super) fn add_import_row(&self, entries: &mut Vec<MenuEntry>, cx: &App) {
        let paths = self.file_tree.read(cx).selected_paths();
        let is_table = paths.len() == 1 && paths[0].is_file() && Format::of(&paths[0]).is_some();
        if !is_table {
            return;
        }
        let Some(row) = MenuEntry::labelled("Import into Database Table...", "weep/csv/import", cx)
        else {
            return;
        };
        let at = entries
            .iter()
            .position(
                |e| matches!(e, MenuEntry::Submenu { label, .. } if label.as_ref() == "Open In"),
            )
            .map(|ix| ix + 1)
            .unwrap_or(entries.len());
        entries.insert(at, row);
    }

    /// The `weep/csv/*` handlers, for the workspace's root element.
    pub(super) fn table_actions<E: InteractiveElement>(e: E, cx: &mut Context<Self>) -> E {
        e.on_action(cx.listener(Self::toggle_table))
            .on_action(cx.listener(Self::toggle_table_header))
            .on_action(cx.listener(Self::import_file))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_export_names_a_new_file() {
        let base = Path::new("/work/space");
        let home = Some(Path::new("/home/me"));
        let nothing = |_: &Path| None;
        let target = |text: &str| export_target(text, base, home, "csv", nothing);
        assert_eq!(target("out.csv"), Ok(PathBuf::from("/work/space/out.csv")));
        // No extension: the format's; any other is kept.
        assert_eq!(target(" out "), Ok(PathBuf::from("/work/space/out.csv")));
        assert_eq!(
            export_target("out", base, home, "json", nothing),
            Ok(PathBuf::from("/work/space/out.json"))
        );
        assert_eq!(target("out.txt"), Ok(PathBuf::from("/work/space/out.txt")));
        assert_eq!(
            target("sub/dir/out"),
            Ok(PathBuf::from("/work/space/sub/dir/out.csv"))
        );
        assert_eq!(target("~/out.csv"), Ok(PathBuf::from("/home/me/out.csv")));
        assert_eq!(target("/tmp/x.csv"), Ok(PathBuf::from("/tmp/x.csv")));
        assert_eq!(target(""), Err(EXPORT_NO_NAME));
        assert_eq!(target("  "), Err(EXPORT_NO_NAME));
        assert_eq!(target("sub/"), Err(EXPORT_NO_NAME));
    }

    #[test]
    fn an_export_writes_over_nothing() {
        let base = Path::new("/w");
        // `/w/data.csv` is a file, `/w/sub` a folder.
        // Compared as paths: on Windows the joined ones have a `\` in them.
        let exists = |p: &Path| {
            if p == Path::new("/w/data.csv") {
                Some(false)
            } else if p == Path::new("/w/sub") {
                Some(true)
            } else {
                None
            }
        };
        let target = |text: &str| export_target(text, base, None, "csv", exists);
        assert_eq!(target("data.csv"), Err(EXPORT_EXISTS));
        // The name the extension would make is taken too.
        assert_eq!(target("data"), Err(EXPORT_EXISTS));
        assert_eq!(target("sub"), Err(EXPORT_FOLDER));
        assert_eq!(target("sub/data"), Ok(PathBuf::from("/w/sub/data.csv")));
        assert_eq!(target("other"), Ok(PathBuf::from("/w/other.csv")));
        // `~` with no home names nothing.
        assert_eq!(target("~/x.csv"), Err(EXPORT_NO_NAME));
    }

    #[test]
    fn an_import_names_a_table_file_that_is_there() {
        let base = Path::new("/w");
        let is_file = |p: &Path| p == Path::new("/w/a.parquet") || p == Path::new("/w/notes.txt");
        let source = |text: &str| import_source(text, base, None, is_file);
        assert_eq!(source("a.parquet"), Ok(PathBuf::from("/w/a.parquet")));
        assert_eq!(source("/w/a.parquet"), Ok(PathBuf::from("/w/a.parquet")));
        assert_eq!(source("b.csv"), Err(IMPORT_NOT_FOUND));
        assert_eq!(source("notes.txt"), Err(IMPORT_NOT_TABLE));
        assert_eq!(source(""), Err(IMPORT_NOT_FOUND));
    }

    #[test]
    fn which_files_are_tables_only() {
        assert!(is_file_table(Path::new("a.parquet"), false));
        assert!(is_file_table(Path::new("a.XLSX"), false));
        assert!(!is_file_table(Path::new("a.csv"), false));
        // A CSV file too big for an editor is read from the disk.
        assert!(is_file_table(Path::new("a.csv"), true));
        assert!(!is_file_table(Path::new("a.txt"), true));
        let actions: Vec<&str> = ExportFormat::ALL.into_iter().map(export_action).collect();
        for id in actions {
            assert!(crate::keymap::action_for(id).is_some(), "{id}");
        }
    }
}
