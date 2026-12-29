//! The HTTP client's app side (`docs/http.md`): a request file's requests
//! run through the common run seams (`pack::file_places` puts a run icon
//! on each request's line; a click starts a `weep.http` row, whose
//! launcher prints the response into a run tab). What is here is the
//! rest:
//!
//! - The environment the workspace's requests run with: chosen in Fleet's
//!   selector form (`weep/http/select-environment`, and a click on the
//!   status bar's item while a request file is the active editor), kept
//!   by its name in `layout.json`, handed to the launcher at each start.
//!   The values stay in the environment files, which only the launcher
//!   reads.
//! - The user's own `weep.http.*` keys on each start.
//! - `run/run-in-context` with the caret anywhere in a request.
//! - The unsaved text of the request files, and of the environment files
//!   their requests read, written before a start, or nothing started; a
//!   rerun's request looked for in its file as it is now.
//! - The response as a document: the run tab's "Open response" row
//!   (`pack::run_offer`) writes the run's responses, in the request
//!   files' own form (`weep_http::show::response_document`), to a file in
//!   WEEP's cache (`http-responses/`, the owner's alone), opened
//!   read-only with its headers folded and its body painted by its
//!   content type through the request files' own layers; the file, if
//!   this process wrote it, goes when its tab closes. Never inside the
//!   workspace. What a killed WEEP left is deleted at the next start
//!   ([`sweep_responses`]).
//! - Editing help (`weep_http::edit`), through the hooks a SQL file's
//!   has (`workspace/sql_complete.rs`): completion of a `{{variable}}`'s
//!   name (the chosen environment's, the file's own, the dynamic ones), a
//!   method, a header's name and a few headers' values in the editor's
//!   popup; `go-to-declaration` on a `{{name}}` to the `@name` line or the
//!   environment file (the private one opened, its value not pointed at);
//!   a name nothing gives a value as a warning. The environment files are
//!   read for names off the main thread; no value is kept, shown or
//!   logged.
//! - While a request file is open and an environment chosen, a `stat` of
//!   its environment files on the workspace's disk poll, off the main
//!   thread: one another program changed has the names looked at again, and
//!   whether the chosen environment is there (the status bar's item).
//!
//! Rule 4: nothing here shows or runs until a request file is open or in
//! the workspace, and nothing is sent until the user starts a request.

use super::console::ConsoleStatus;
use super::settings_menu::Selects;
use super::*;
use crate::document::{DocumentEvent, Problem, Severity};
use crate::editor::smart::Candidate;
use crate::selector_popup::{Choice, Entry};
use gpui::{Subscription, WeakEntity};
use std::collections::HashMap;
use std::fs::File;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;
use weep_http::edit::{self, ItemKind};
use weep_http::rows::Started;
use weep_lsp::lsp_types::{
    self as lsp, CompletionItem, CompletionItemKind, CompletionItemLabelDetails,
};
use weep_run::RunConfig;
use weep_search::followed::FileStamp;

/// The chars after which a request file's view asks for completion by
/// itself (beside a word typed): a variable's opening brace and a
/// dynamic variable's `$`.
const TRIGGERS: [char; 2] = ['{', '$'];

/// Bumped by each completion request; an older one's answer is dropped.
static EPOCH: AtomicU64 = AtomicU64::new(0);

/// The document's diagnostic source the unresolved names are under.
pub(super) const INSPECTIONS: &str = "weep-http-inspections";
/// How long after the last edit a request file is looked at again.
const INSPECT_DELAY: Duration = Duration::from_millis(500);

/// The folder of the response documents in WEEP's cache.
const RESPONSES: &str = "http-responses";

/// The response documents' folder, in WEEP's cache (the registries' rule,
/// which knows Windows' `%LOCALAPPDATA%`).
fn responses_dir() -> Option<PathBuf> {
    super::manifest::cache_dir(RESPONSES, |k| std::env::var_os(k))
}

/// The response documents this process wrote and has not deleted, by the
/// very paths they were written to: the only files deleted here. Where a
/// path merely lies in the cache folder decides nothing: one with a `..`
/// in it names a file somewhere else.
/// Each with its folder's [`IN_USE`] file, locked while the document is
/// open: the system lets go of the lock however this process ends.
static WRITTEN: Mutex<Vec<(PathBuf, Option<File>)>> = Mutex::new(Vec::new());

/// The file in a response document's folder its WEEP holds a lock on.
const IN_USE: &str = ".in-use";
/// The file in the documents' folder locked while a document's folder is
/// made, and while the left ones are deleted.
const MAKING: &str = ".making";

/// [`MAKING`], locked, and unlocked in so many words when dropped. Closing
/// the file is not enough on Unix: a process another thread starts at that
/// moment has a copy of every open file until its `exec`, and the lock
/// stays as long as the last copy.
struct Making(File);

impl Making {
    /// Waits for the lock; `None` where the disk knows none.
    fn wait(base: &Path) -> Option<Making> {
        let file = File::create(base.join(MAKING)).ok()?;
        file.lock().is_ok().then_some(Making(file))
    }

    /// `None` as well while another WEEP holds it.
    fn now(base: &Path) -> Option<Making> {
        let file = File::create(base.join(MAKING)).ok()?;
        file.try_lock().is_ok().then_some(Making(file))
    }
}

impl Drop for Making {
    fn drop(&mut self) {
        let _ = self.0.unlock();
    }
}

/// How old a folder without [`IN_USE`] must be to count as left: a WEEP
/// from before 2026-12-25, which locked nothing, may still show it.
const UNMARKED: Duration = Duration::from_secs(24 * 60 * 60);

/// The next response folder's number, one for all of WEEP's windows.
static RESPONSE: AtomicU64 = AtomicU64::new(1);

fn written() -> std::sync::MutexGuard<'static, Vec<(PathBuf, Option<File>)>> {
    WRITTEN.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether `path` is shown as a response document: read-only, with
/// nothing in it to run, not among the recent files. One this process
/// wrote, or one an earlier WEEP left in the folder; its real place
/// counts.
pub(super) fn is_response(path: &Path) -> bool {
    // Asked of every file: the disk only for a path that names the folder.
    let named = path.components().any(|c| c.as_os_str() == RESPONSES);
    named && (is_written(path) || responses_dir().is_some_and(|dir| really_in(path, &dir)))
}

/// Whether the file `path` names lies in `dir` once links and `..` are
/// followed.
fn really_in(path: &Path, dir: &Path) -> bool {
    match (path.canonicalize(), dir.canonicalize()) {
        (Ok(path), Ok(dir)) => path.starts_with(dir),
        _ => false,
    }
}

/// A response document's file name for the run named `run`: the name
/// with what a file name cannot hold replaced.
fn response_file_name(run: &str) -> String {
    let name = file_stem(run);
    let name = name.strip_suffix(".http").unwrap_or(&name);
    let name = name.strip_suffix(".rest").unwrap_or(name);
    if name.is_empty() {
        "response.http".to_string()
    } else {
        format!("{name} response.http")
    }
}

/// The file name of what Docker knows of the object named `name`
/// (`workspace/docker.rs`), kept as a response is.
pub(super) fn inspection_file_name(name: &str) -> String {
    format!("{} inspect.json", file_stem(name))
        .trim_start()
        .to_string()
}

/// `name` with what a file name cannot hold replaced, and cut.
fn file_stem(run: &str) -> String {
    let mut name: String = run
        .chars()
        .map(|c| {
            if c.is_alphanumeric() || matches!(c, ' ' | '-' | '_' | '.' | '#') {
                c
            } else {
                '_'
            }
        })
        .collect();
    name.truncate(name.char_indices().nth(60).map_or(name.len(), |(b, _)| b));
    name.trim().trim_matches('.').to_string()
}

/// The rows of a response document's status lines: where its headers
/// fold.
fn status_rows(document: &str) -> Vec<usize> {
    let mut opens = true;
    let mut rows = Vec::new();
    for (row, line) in document.lines().enumerate() {
        if opens && weep_http::parse::is_status_line(line) {
            rows.push(row);
        }
        opens = line.starts_with("###");
    }
    rows
}

/// Writes a response document for the owner alone, in a folder made for
/// it in `base`: never over a file or into a folder that is there already,
/// whichever process or window made it.
fn write_response(base: &Path, name: &str, text: &str) -> std::io::Result<PathBuf> {
    let mut folders = std::fs::DirBuilder::new();
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::{DirBuilderExt, OpenOptionsExt};
        folders.mode(0o700);
        options.mode(0o600);
    }
    folders.recursive(true).create(base)?;
    folders.recursive(false);
    // Held to the end of this function, so that no other WEEP's start
    // takes the folder for a left one before it is marked. Where the disk
    // knows no locks nothing is deleted at a start either.
    let _making = Making::wait(base);
    let folder = loop {
        // An earlier process of the same id may have left its own.
        let number = RESPONSE.fetch_add(1, Ordering::SeqCst);
        let folder = base.join(format!("{}-{number}", std::process::id()));
        match folders.create(&folder) {
            Ok(()) => break folder,
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
            Err(e) => return Err(e),
        }
    };
    let in_use = File::create(folder.join(IN_USE))
        .ok()
        .filter(|f| f.try_lock().is_ok());
    let path = folder.join(name);
    use std::io::Write;
    let mut file = options.open(&path)?;
    // From here on the file is WEEP's own, also when it is not whole.
    written().push((path.clone(), in_use));
    if let Err(e) = file.write_all(text.as_bytes()) {
        drop(file);
        delete_response(&path);
        return Err(e);
    }
    Ok(path)
}

/// Deletes the response document at `path`, if this process wrote it, and
/// the folder made for it, if nothing else is in it. Whether it was one.
fn delete_response(path: &Path) -> bool {
    let mut written = written();
    let Some(ix) = written.iter().position(|(p, _)| p == path) else {
        return false;
    };
    let (path, in_use) = written.swap_remove(ix);
    drop(written);
    let _ = std::fs::remove_file(&path);
    // Closed first: Windows deletes no open file.
    drop(in_use);
    if let Some(folder) = path.parent() {
        let _ = std::fs::remove_file(folder.join(IN_USE));
        let _ = std::fs::remove_dir(folder);
    }
    true
}

/// Whether this process wrote the response document at `path`, and has not
/// deleted it.
fn is_written(path: &Path) -> bool {
    written().iter().any(|(p, _)| p == path)
}

/// WEEP quits: the response documents of all its windows are deleted.
pub(super) fn delete_responses() {
    let paths: Vec<PathBuf> = written().iter().map(|(p, _)| p.clone()).collect();
    for path in paths {
        delete_response(&path);
    }
}

/// What `tabs/reopen-closed-tab` gets back of a closed tab of the file at
/// `path`: nothing for a response document, whose file goes with its tab.
pub(super) fn reopens(path: PathBuf, slot: Option<(usize, usize)>) -> Option<Closed> {
    (!is_response(&path)).then_some(Closed::File(ClosedFile { path, slot }))
}

/// At WEEP's start, before a window opens: the response documents a WEEP
/// that was killed left in the cache are deleted. One another running WEEP
/// shows stays.
pub fn sweep_responses() {
    if let Some(dir) = responses_dir() {
        sweep(&dir, UNMARKED);
    }
}

/// Deletes the left response documents in `base`: of the folders named as
/// [`write_response`] names them, those whose lock nobody holds, and those
/// with none that are older than `unmarked`. In them only what WEEP writes
/// goes; a folder with anything else in it stays, with that.
fn sweep(base: &Path, unmarked: Duration) {
    let Ok(folders) = std::fs::read_dir(base) else {
        return;
    };
    // Another WEEP is writing or sweeping: the next start's turn.
    let Some(_making) = Making::now(base) else {
        return;
    };
    for folder in folders.flatten() {
        // A link is no folder here: nothing is followed out of the cache.
        let is_folder = folder.file_type().is_ok_and(|t| t.is_dir());
        if !is_folder || !folder.file_name().to_str().is_some_and(is_folder_name) {
            continue;
        }
        let folder = folder.path();
        let mark = folder.join(IN_USE);
        let left = match File::options().write(true).open(&mark) {
            Ok(file) => file.try_lock().is_ok(),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => folder
                .metadata()
                .and_then(|m| m.modified())
                .is_ok_and(|at| at.elapsed().is_ok_and(|age| age >= unmarked)),
            Err(_) => false,
        };
        if !left {
            continue;
        }
        for file in std::fs::read_dir(&folder).into_iter().flatten().flatten() {
            let name = file.file_name();
            if name.to_str().is_some_and(is_response_name) {
                let _ = std::fs::remove_file(file.path());
            }
        }
        let _ = std::fs::remove_file(&mark);
        let _ = std::fs::remove_dir(&folder);
    }
}

/// Whether [`write_response`] names a folder so: a process's id and a
/// number.
fn is_folder_name(name: &str) -> bool {
    let number = |s: &str| !s.is_empty() && s.bytes().all(|b| b.is_ascii_digit());
    name.split_once('-')
        .is_some_and(|(pid, n)| number(pid) && number(n))
}

/// Whether [`response_file_name`] or [`inspection_file_name`] gives such a
/// name.
fn is_response_name(name: &str) -> bool {
    ["response.http", "inspect.json"].iter().any(|kept| {
        name.strip_suffix(kept)
            .is_some_and(|n| n.is_empty() || n.ends_with(' '))
    })
}

/// Whether two paths name one file.
fn same_file(a: &Path, b: &Path) -> bool {
    a == b || matches!((a.canonicalize(), b.canonicalize()), (Ok(a), Ok(b)) if a == b)
}

fn item_kind(kind: ItemKind) -> CompletionItemKind {
    match kind {
        ItemKind::Environment | ItemKind::InPlace => CompletionItemKind::VARIABLE,
        ItemKind::Dynamic => CompletionItemKind::FUNCTION,
        ItemKind::Method => CompletionItemKind::KEYWORD,
        ItemKind::Header => CompletionItemKind::FIELD,
        ItemKind::Value => CompletionItemKind::VALUE,
    }
}

/// The editor's candidates for the items, in their order on equal scores.
fn candidates(completion: edit::Completion) -> Vec<Candidate> {
    let replace = completion.replace;
    completion
        .items
        .into_iter()
        .enumerate()
        .map(|(i, it)| Candidate {
            item: CompletionItem {
                kind: Some(item_kind(it.kind)),
                label_details: it.detail.map(|detail| CompletionItemLabelDetails {
                    detail: None,
                    description: Some(detail.to_string()),
                }),
                sort_text: Some(format!("{i:05}")),
                filter_text: Some(it.label.clone()),
                insert_text: Some(it.insert),
                insert_text_format: Some(lsp::InsertTextFormat::PLAIN_TEXT),
                label: it.label,
                ..Default::default()
            },
            server: None,
            replace: Some(replace.clone()),
            additional: Vec::new(),
        })
        .collect()
}

/// Whether a completion popup comes by itself with `before` the two
/// chars before the caret: after a name's char, a `{{`, a `$` in a
/// variable, or a media type's `/`.
fn typed(before: (Option<char>, Option<char>)) -> bool {
    match before {
        (Some('{'), Some('{')) => true,
        (_, Some('{')) => false,
        (_, Some(c)) => c.is_alphanumeric() || matches!(c, '_' | '-' | '$' | '.' | '/'),
        _ => false,
    }
}

/// The selector's and the status item's words for no environment.
const NONE: &str = "No Environment";

pub(super) struct State {
    /// The chosen environment's name.
    environment: Option<String>,
    /// The request files' documents watched for names nothing gives, and
    /// the environment files' for their saves.
    docs: Vec<Watched>,
    /// A look at the environment files' stamps is under way.
    looking: bool,
}

/// A document watched, and for a request file what its last look read.
struct Watched {
    doc: WeakEntity<Document>,
    _events: Subscription,
    seen: Seen,
}

/// What a look at a request file read of its environment files.
#[derive(Clone, Default)]
struct Seen {
    /// The files as they were, by the places they may lie at; none while no
    /// environment is chosen, when nothing depends on them.
    stamps: Stamps,
    /// The chosen environment, when no file has it.
    missing: Option<String>,
}

type Stamps = HashMap<PathBuf, Option<FileStamp>>;

/// The environment files of the request file at `path` as they are now.
fn stamps(path: &Path, root: &Path) -> Stamps {
    weep_http::env::places(path, root)
        .into_iter()
        .map(|place| {
            let stamp = FileStamp::read(&place);
            (place, stamp)
        })
        .collect()
}

/// Whether a file is another now, came or went.
fn changed(stamps: &Stamps) -> bool {
    stamps
        .iter()
        .any(|(path, stamp)| FileStamp::read(path) != *stamp)
}

impl State {
    pub(super) fn load(root: &Path) -> State {
        State {
            environment: Layout::load_http_environment(root),
            docs: Vec::new(),
            looking: false,
        }
    }
}

/// The selector's rows: no environment first, then the file's own.
fn environment_entries(names: &[String]) -> Vec<Entry> {
    let mut entries = vec![Entry::Choice(Choice {
        key: String::new(),
        name: NONE.to_string(),
    })];
    if !names.is_empty() {
        entries.push(Entry::Separator);
    }
    entries.extend(names.iter().map(|name| {
        Entry::Choice(Choice {
            key: name.clone(),
            name: name.clone(),
        })
    }));
    entries
}

/// The status item's text and tooltip; `missing`: no file has the chosen
/// environment.
fn status_words(chosen: Option<&str>, missing: bool) -> (String, String) {
    match chosen {
        Some(name) if missing => (
            name.to_string(),
            format!("No environment file of this request file has the environment \"{name}\". Click to choose another"),
        ),
        Some(name) => (
            name.to_string(),
            format!("Requests run with the environment \"{name}\". Click to choose another"),
        ),
        None => (
            NONE.to_string(),
            "Requests run with no environment. Click to choose one".to_string(),
        ),
    }
}

/// The request files `steps` send from, their dependencies' among them, and
/// where the environment files a step reads its values from may lie.
fn request_files(steps: &[crate::run_tool::RunStep]) -> Vec<PathBuf> {
    let mut files: Vec<PathBuf> = steps
        .iter()
        .filter(|step| weep_run::http::is_row(&step.kind))
        .filter_map(|step| weep_http::Call::parse(&step.command.args))
        .flat_map(|call| {
            let mut files = match call.environment {
                Some(_) => weep_http::env::places(&call.file, &call.root),
                None => Vec::new(),
            };
            files.push(call.file);
            files
        })
        .collect();
    files.sort();
    files.dedup();
    files
}

/// The request the caret (a char offset) is in: the last that starts at
/// or before it, the first for a caret above them all.
fn request_at(file: &weep_http::HttpFile, caret: usize) -> Option<&weep_http::Request> {
    file.requests
        .iter()
        .rev()
        .find(|r| r.line.start <= caret)
        .or_else(|| file.requests.first())
}

impl Workspace {
    /// The active editor's file, when it is a request file.
    fn http_file(&self, cx: &App) -> Option<PathBuf> {
        let path = self.active_editor()?.read(cx).path(cx)?;
        // A response document is no file to run or to choose for.
        (crate::pack::requests_file(&path) && !is_response(&path)).then_some(path)
    }

    /// The status bar's item, while a request file is the active editor.
    pub(in crate::workspace) fn http_status(&self, cx: &App) -> Option<ConsoleStatus> {
        self.http_file(cx)?;
        let document = self.active_editor()?.read(cx).document.entity_id();
        let chosen = self.http.environment.as_deref();
        // Of the last look; one for another choice says nothing.
        let watched = self.http.docs.iter();
        let missing = chosen.is_some()
            && watched
                .filter(|w| w.doc.entity_id() == document)
                .any(|w| w.seen.missing.as_deref() == chosen);
        let (text, tooltip) = status_words(chosen, missing);
        Some(ConsoleStatus {
            text: text.into(),
            tooltip: tooltip.into(),
            bad: missing,
        })
    }

    /// A click on the status bar's last item: a request file's
    /// environment, else a SQL file's connection.
    pub(in crate::workspace) fn file_status_clicked(
        &mut self,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.http_file(cx).is_some() && self.console_status(cx).is_none() {
            self.select_http_environment(&SelectHttpEnvironment, window, cx);
        } else {
            self.console_status_clicked(window, cx);
        }
    }

    /// `weep/http/select-environment`: the environments of the active
    /// request file (its folder's environment files and those above it),
    /// in Fleet's selector. Reads the files' names of environments; no
    /// value is shown.
    fn select_http_environment(
        &mut self,
        _: &SelectHttpEnvironment,
        _: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // Where a request file is: one in the workspace, or the one open.
        if !self.present.runs_type(weep_run::http::TYPE) && self.http_file(cx).is_none() {
            cx.propagate();
            return;
        }
        let Some(path) = self.http_file(cx) else {
            self.notify(
                Level::Info,
                "No request file",
                Some(
                    "Open a .http or .rest file to choose the environment its requests run with"
                        .into(),
                ),
                cx,
            );
            return;
        };
        let environments = weep_http::env::read(&path, &self.root);
        if let Some((file, why)) = environments.problems.first() {
            let file = file.strip_prefix(&self.root).unwrap_or(file);
            let message = format!("{}: {why}", file.display());
            self.notify(
                Level::Info,
                "An environment file is not read",
                Some(message),
                cx,
            );
        }
        let current = self.http.environment.clone().unwrap_or_default();
        self.open_selector(
            Selects::HttpEnvironment,
            "HTTP Environment",
            "Select environment",
            environment_entries(environments.names()),
            current,
            "No environments found",
            cx,
        );
    }

    /// The selector's choice: kept with the workspace's layout.
    pub(super) fn http_environment_chosen(&mut self, key: &str, cx: &mut Context<Self>) {
        let name = Some(key).filter(|k| !k.is_empty());
        self.http.environment = name.map(str::to_string);
        Layout::save_http_environment(&self.root, name);
        // What has a value depends on the environment.
        self.http_inspect_all(cx);
        cx.notify();
    }

    /// What a `weep.http` row's start adds to its call: the chosen
    /// environment and the user's own settings (never a workspace's).
    pub(super) fn http_start(&self, cx: &App) -> weep_run::http::Start {
        let settings = Self::settings(cx);
        weep_run::http::Start {
            environment: self.http.environment.clone(),
            follow_redirects: settings.weep_http_follow_redirects(),
            timeout: settings.weep_http_timeout(),
            outside_files: settings.weep_http_files_outside_workspace(),
            system_environment: settings.weep_http_system_environment(),
            ca_file: settings.weep_http_ca_file(),
        }
    }

    /// Before the steps of a start run: the unsaved text of every request
    /// file they send from, and of the environment files their values come
    /// from, is written, since the launcher reads the files.
    /// Where it could not be written nothing starts: what is on the disk
    /// is not the request the user sees.
    pub(super) fn http_save_request_files(
        &mut self,
        steps: &[crate::run_tool::RunStep],
        cx: &mut Context<Self>,
    ) -> Result<(), String> {
        let files = request_files(steps);
        if files.is_empty() {
            return Ok(());
        }
        let unsaved = |this: &Self, cx: &App| -> Vec<(EntityId, PathBuf)> {
            this.documents
                .iter()
                .filter(|d| d.read(cx).is_dirty())
                .filter_map(|d| Some((d.entity_id(), d.read(cx).path.clone()?)))
                .filter(|(_, path)| files.iter().any(|file| same_file(file, path)))
                .collect()
        };
        let open: Vec<EntityId> = unsaved(self, cx).into_iter().map(|(id, _)| id).collect();
        self.save_documents(&open, cx);
        // A document whose save failed, or that no tab shows, is still so.
        match unsaved(self, cx).first() {
            Some((_, path)) => Err(format!(
                "Nothing was sent: the changes in {} are not saved",
                path.file_name().unwrap_or_default().display()
            )),
            None => Ok(()),
        }
    }

    /// The text of the request file a row names, as a start sends it: the
    /// open document's, which is written first, else the disk's.
    fn http_row_file(&self, config: &RunConfig, cx: &App) -> Option<(PathBuf, String)> {
        let file = config.rest.get("file").and_then(|v| v.as_str())?;
        let path = self.root.join(file);
        let open = self
            .documents
            .iter()
            .map(|d| d.read(cx))
            .find(|d| d.path.as_deref().is_some_and(|open| same_file(open, &path)));
        let text = match open {
            Some(document) => document.buffer.text(),
            None => std::fs::read_to_string(&path).ok()?,
        };
        Some((path, text))
    }

    /// A request's row about to start, with what finds the request again
    /// in its file by the next rerun; a row of run.json and any other
    /// type's as it is.
    pub(super) fn http_started(&self, mut config: RunConfig, cx: &App) -> RunConfig {
        if weep_run::http::is_row(&config.kind) && config.line.is_none() {
            let request = config.rest.get("request").and_then(|v| v.as_str());
            let started = request.and_then(|request| {
                let (_, text) = self.http_row_file(&config, cx)?;
                Started::of(&text, request)
            });
            if let Some(started) = started {
                started.keep(&mut config.rest);
            }
        }
        config
    }

    /// The row that runs the request `config` was started for, as its file
    /// is now: `#2` may be another's place by then. An error says it is
    /// gone. A row of run.json as the file has it now; any other row as it
    /// is.
    pub(super) fn http_row_now(&self, config: &RunConfig, cx: &App) -> Result<RunConfig, String> {
        if !weep_run::http::is_row(&config.kind) {
            return Ok(config.clone());
        }
        if config.line.is_some() {
            let configs = self.run_configurations(cx)?;
            let now = configs
                .iter()
                .find(|c| *c == config)
                .or_else(|| configs.iter().find(|c| c.name == config.name));
            return now.cloned().ok_or_else(|| {
                format!(
                    "Nothing was sent: '{}' is no longer in run.json",
                    config.name
                )
            });
        }
        let request = config.rest.get("request").and_then(|v| v.as_str());
        let Some((started, request)) = Started::kept(&config.rest).zip(request) else {
            return Ok(config.clone());
        };
        self.http_row_file(config, cx)
            .and_then(|(path, text)| started.row_in(&path, &self.root, &text, request))
            .and_then(|row| serde_json::from_value(row).ok())
            .ok_or_else(|| {
                format!(
                    "Nothing was sent: the request '{}' is no longer in its file",
                    config.name
                )
            })
    }

    /// In a request file, the row of the request the caret is in
    /// (`run/run-in-context` anywhere in a request, not only on its
    /// first line).
    pub(super) fn http_request_at_caret(&self, cx: &App) -> Option<RunConfig> {
        let path = self.http_file(cx)?;
        let editor = self.active_editor()?.read(cx);
        let text = editor.document.read(cx).buffer.text();
        let file = weep_http::parse(&text);
        let request = request_at(&file, editor.cursor.selection.head)?;
        let row = weep_http::rows::row(&path, &self.root, &file, request);
        serde_json::from_value(row).ok()
    }
}

impl Workspace {
    /// The click on a run tab's "Open response": the run's responses as
    /// a read-only document in WEEP's cache, its headers folded.
    pub(super) fn http_open_response(
        &mut self,
        view: &Entity<crate::run_tool::RunView>,
        cx: &mut Context<Self>,
    ) {
        let (output, name) = {
            let view = view.read(cx);
            (view.step_output(), view.name().to_string())
        };
        let Some(text) = weep_http::show::response_document(&output) else {
            return;
        };
        let name = response_file_name(&name);
        let Some(path) = self.open_kept_text("Cannot open the response", &name, &text, cx) else {
            return;
        };
        let editor = self
            .active_editor()
            .filter(|e| e.read(cx).path(cx).as_deref() == Some(path.as_path()))
            .cloned();
        if let Some(editor) = editor {
            let rows = status_rows(&text);
            editor.update(cx, |e, cx| {
                for row in rows.into_iter().rev() {
                    e.fold_at_row(row, cx);
                }
                e.goto(0, 0, cx);
            });
        }
        self.focus_active_editor(cx);
    }

    /// Opens `text` as a response document is opened: a read-only file of
    /// the owner's alone in WEEP's cache, gone with its tab. `failed` is
    /// the title a failure is said under.
    pub(super) fn open_kept_text(
        &mut self,
        failed: &str,
        name: &str,
        text: &str,
        cx: &mut Context<Self>,
    ) -> Option<PathBuf> {
        let Some(dir) = responses_dir() else {
            let why = "WEEP has no cache folder to keep it in".to_string();
            self.notify_error(failed, why, cx);
            return None;
        };
        match write_response(&dir, name, text) {
            Ok(path) => {
                self.record_history(cx);
                self.open_path(path.clone(), false, cx);
                Some(path)
            }
            Err(e) => {
                self.notify_error(failed, format!("{}: {e}", dir.display()), cx);
                None
            }
        }
    }

    /// A document no tab of this window shows any more: a response
    /// document's file goes with its last tab, and its folder. Another
    /// window may show it: the tab was moved or copied there.
    pub(super) fn http_document_closed(&mut self, path: &Path, cx: &Context<Self>) {
        if is_written(path) && !closing::shown_elsewhere(path, cx.entity_id(), cx) {
            delete_response(path);
        }
    }

    /// The window closes: its response documents' files go as if their tabs
    /// had closed.
    pub(super) fn http_drop_responses(&mut self, cx: &Context<Self>) {
        let open: Vec<PathBuf> = self
            .documents
            .iter()
            .filter_map(|d| d.read(cx).path.clone())
            .collect();
        for path in open {
            self.http_document_closed(&path, cx);
        }
    }

    fn is_http_editor(&self, editor: &Entity<EditorView>, cx: &App) -> bool {
        editor
            .read(cx)
            .path(cx)
            .is_some_and(|p| crate::pack::requests_file(&p) && !is_response(&p))
    }

    /// Whether `editor` shows a request file, set up here for completion.
    pub(super) fn http_editor_created(
        &mut self,
        editor: &Entity<EditorView>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_http_editor(editor, cx) {
            return false;
        }
        editor.update(cx, |e, cx| {
            e.set_smart(true, TRIGGERS.to_vec(), Vec::new(), cx)
        });
        true
    }

    /// A request file's view: its requests go to no server.
    pub(super) fn http_owns(&self, editor: &Entity<EditorView>, cx: &App) -> bool {
        self.is_http_editor(editor, cx)
    }

    /// Completion at the caret of a request file's view. The chosen
    /// environment's files are read off the main thread for its
    /// variables' names; nothing of their values leaves that thread.
    pub(super) fn http_completion(
        &mut self,
        editor: &Entity<EditorView>,
        explicit: bool,
        cx: &mut Context<Self>,
    ) {
        let Some(path) = editor.read(cx).path(cx) else {
            return;
        };
        let (text, caret, version) = editor.update(cx, |e, cx| {
            let caret = e.caret(cx);
            let b = &e.document.read(cx).buffer;
            (b.text(), caret, b.version())
        });
        let mut before = text.chars().take(caret).skip(caret.saturating_sub(2));
        let before = match (before.next(), before.next()) {
            (one, None) => (None, one),
            two => two,
        };
        if !explicit && !typed(before) {
            return;
        }
        let root = self.root.clone();
        let chosen = self.http.environment.clone();
        let epoch = EPOCH.fetch_add(1, Ordering::SeqCst) + 1;
        let editor = editor.clone();
        cx.spawn(async move |this, cx| {
            let completion = cx
                .background_spawn(async move {
                    let environments = chosen
                        .as_deref()
                        .map(|_| weep_http::env::read(&path, &root));
                    let variables = environments
                        .as_ref()
                        .zip(chosen.as_deref())
                        .and_then(|(all, name)| all.get(name));
                    edit::complete(&text, caret, variables)
                })
                .await;
            if EPOCH.load(Ordering::SeqCst) != epoch {
                return;
            }
            let candidates = candidates(completion);
            let _ = this.update(cx, |_, cx| {
                editor.update(cx, |e, cx| {
                    e.show_completions(candidates, version, false, explicit, cx)
                })
            });
        })
        .detach();
    }

    /// `go-to-declaration` (and Ctrl+click) on a `{{name}}` of a request
    /// file: the environment file that gives the chosen environment's
    /// value (the public one at the name; the private one opened, nothing
    /// in it selected), else the file's own `@name` line. Whether the
    /// place was a variable's (the servers are not asked then).
    pub(super) fn http_declaration(
        &mut self,
        editor: &Entity<EditorView>,
        offset: Option<usize>,
        cx: &mut Context<Self>,
    ) -> bool {
        if !self.is_http_editor(editor, cx) {
            return false;
        }
        let Some(path) = editor.read(cx).path(cx) else {
            return false;
        };
        let (text, caret) = editor.update(cx, |e, cx| {
            let caret = offset.unwrap_or_else(|| e.caret(cx));
            (e.document.read(cx).buffer.text(), caret)
        });
        let Some(used) = edit::use_at(&text, caret) else {
            return false;
        };
        if used.name.starts_with('$') {
            return true;
        }
        // The environment's value goes over the file's own, so its place
        // is the declaration where it has one.
        let from_environment = self
            .http
            .environment
            .as_deref()
            .and_then(|chosen| weep_http::env::declared(&path, &self.root, chosen, &used.name));
        if let Some(declared) = from_environment {
            self.record_history(cx);
            self.open_path(declared.path.clone(), false, cx);
            let opened = self
                .active_editor()
                .filter(|e| e.read(cx).path(cx).as_deref() == Some(declared.path.as_path()))
                .cloned();
            if let (Some(opened), Some(name)) = (opened, declared.name) {
                opened.update(cx, |e, cx| e.select_range(name, cx));
            }
            self.focus_active_editor(cx);
            return true;
        }
        match edit::declared_in_file(&text, &used.name) {
            Some(name) => {
                self.record_history(cx);
                editor.update(cx, |e, cx| e.select_range(name, cx));
            }
            None => self.notify(
                Level::Info,
                "No declaration",
                Some(match self.http.environment.as_deref() {
                    Some(chosen) => format!(
                        "{{{{{}}}}} is in no \"@name = value\" line of this file and not in the environment \"{chosen}\"",
                        used.name
                    ),
                    None => format!(
                        "{{{{{}}}}} is in no \"@name = value\" line of this file, and no environment is chosen",
                        used.name
                    ),
                }),
                cx,
            ),
        }
        true
    }

    /// A document was made: a response document is read-only; a request
    /// file's is looked at for names nothing gives a value, now and after
    /// its edits; an environment file's save has them all looked at again.
    pub(super) fn http_document_opened(&mut self, doc: &Entity<Document>, cx: &mut Context<Self>) {
        let Some(path) = doc.read(cx).path.clone() else {
            return;
        };
        if is_response(&path) {
            doc.update(cx, |d, cx| d.hold_read_only(cx));
            return;
        }
        let environment_file = weep_http::env::is_environment_file(&path);
        if !environment_file && !crate::pack::requests_file(&path) {
            return;
        }
        let events = cx.subscribe(
            doc,
            move |this, doc, event: &DocumentEvent, cx| match event {
                DocumentEvent::Saved if environment_file => this.http_inspect_all(cx),
                DocumentEvent::Changed if !environment_file => {
                    this.http_inspect(&doc, INSPECT_DELAY, cx)
                }
                _ => {}
            },
        );
        self.http.docs.retain(|w| w.doc.upgrade().is_some());
        self.http.docs.push(Watched {
            doc: doc.downgrade(),
            _events: events,
            seen: Seen::default(),
        });
        if !environment_file {
            self.http_inspect(doc, Duration::ZERO, cx);
        }
    }

    /// Every open request file looked at again: the environment was
    /// chosen, or an environment file saved.
    fn http_inspect_all(&mut self, cx: &mut Context<Self>) {
        let docs: Vec<Entity<Document>> = self
            .http
            .docs
            .iter()
            .filter_map(|w| w.doc.upgrade())
            .collect();
        for doc in docs {
            let request_file = doc
                .read(cx)
                .path
                .as_deref()
                .is_some_and(|p| !weep_http::env::is_environment_file(p));
            if request_file {
                self.http_inspect(&doc, Duration::ZERO, cx);
            }
        }
    }

    /// On the disk poll: whether another program changed an environment file
    /// an open request file was last looked at with (WEEP's own save has it
    /// looked at already, and is seen here no second time). Nothing is asked
    /// of the disk while no request file is open or no environment chosen.
    pub(super) fn http_watch_environments(&mut self, cx: &mut Context<Self>) {
        if self.http.looking || self.http.environment.is_none() {
            return;
        }
        let watched: Vec<(WeakEntity<Document>, Stamps)> = self
            .http
            .docs
            .iter()
            .filter(|w| !w.seen.stamps.is_empty() && w.doc.upgrade().is_some())
            .map(|w| (w.doc.clone(), w.seen.stamps.clone()))
            .collect();
        if watched.is_empty() {
            return;
        }
        self.http.looking = true;
        cx.spawn(async move |this, cx| {
            let stale = cx
                .background_spawn(async move {
                    watched
                        .into_iter()
                        .filter(|(_, stamps)| changed(stamps))
                        .map(|(doc, _)| doc)
                        .collect::<Vec<_>>()
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.http.looking = false;
                for doc in stale.iter().filter_map(WeakEntity::upgrade) {
                    this.http_inspect(&doc, Duration::ZERO, cx);
                }
            });
        })
        .detach();
    }

    /// Looks at a request file after `delay`, unless it was edited
    /// meanwhile: each `{{name}}` nothing gives a value is a warning.
    fn http_inspect(&mut self, doc: &Entity<Document>, delay: Duration, cx: &mut Context<Self>) {
        let Some(path) = doc.read(cx).path.clone() else {
            return;
        };
        let version = doc.read(cx).buffer.version();
        let doc = doc.clone();
        cx.spawn(async move |this, cx| {
            if !delay.is_zero() {
                cx.background_executor().timer(delay).await;
            }
            let Ok(Some((text, root, chosen))) = this.update(cx, |this, cx| {
                let d = doc.read(cx);
                (d.buffer.version() == version).then(|| {
                    (
                        d.buffer.text(),
                        this.root.clone(),
                        this.http.environment.clone(),
                    )
                })
            }) else {
                return;
            };
            let asked = chosen.clone();
            let (found, seen) = cx
                .background_spawn(async move {
                    // Before the files are read: a change meanwhile is seen
                    // by the next poll.
                    let stamps = match chosen {
                        Some(_) => stamps(&path, &root),
                        None => Stamps::new(),
                    };
                    let environments = chosen
                        .as_deref()
                        .map(|_| weep_http::env::read(&path, &root));
                    let missing = chosen.clone().filter(|name| {
                        environments
                            .as_ref()
                            .is_some_and(|all| all.get(name).is_none())
                    });
                    let variables = chosen.as_deref().map(|name| {
                        let found = environments.as_ref().and_then(|all| all.get(name));
                        (name, found.cloned().unwrap_or_default())
                    });
                    let found =
                        edit::unresolved(&text, variables.as_ref().map(|(name, v)| (*name, v)));
                    (found, Seen { stamps, missing })
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                // Another environment was chosen meanwhile: its own look
                // follows.
                if this.http.environment != asked {
                    return;
                }
                let id = doc.entity_id();
                if let Some(w) = this.http.docs.iter_mut().find(|w| w.doc.entity_id() == id) {
                    if w.seen.missing != seen.missing {
                        cx.notify();
                    }
                    w.seen = seen;
                }
                doc.update(cx, |d, cx| {
                    if d.buffer.version() == version {
                        let problems = found
                            .into_iter()
                            .map(|u| Problem {
                                range: u.range,
                                message: u.message,
                                severity: Severity::Warning,
                                unused: false,
                                deprecated: false,
                                diagnostic: None,
                            })
                            .collect();
                        d.set_diagnostics_from(INSPECTIONS, version, problems, cx);
                    }
                })
            });
        })
        .detach();
    }
}

/// The HTTP client's action on the workspace's root.
pub(in crate::workspace) fn actions(d: Div, cx: &Context<Workspace>) -> Div {
    d.on_action(cx.listener(Workspace::select_http_environment))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_selector_lists_no_environment_then_the_files_own() {
        let entries = environment_entries(&["dev".to_string(), "prod".to_string()]);
        assert_eq!(entries.len(), 4);
        assert!(matches!(&entries[0], Entry::Choice(c) if c.key.is_empty() && c.name == NONE));
        assert_eq!(entries[1], Entry::Separator);
        assert!(matches!(&entries[3], Entry::Choice(c) if c.key == "prod"));
        assert_eq!(environment_entries(&[]).len(), 1);
    }

    #[test]
    fn a_response_document_is_named_for_its_run_and_folds_at_its_status_lines() {
        assert_eq!(
            response_file_name("List the users"),
            "List the users response.http"
        );
        assert_eq!(
            response_file_name("users.http #3"),
            "users.http #3 response.http"
        );
        assert_eq!(response_file_name("a/b\\c:d"), "a_b_c_d response.http");
        assert_eq!(response_file_name("../.."), "_ response.http");
        assert_eq!(response_file_name(""), "response.http");
        assert!(response_file_name(&"x".repeat(500)).len() < 80);
        // Docker's inspections are kept and swept the same way.
        assert_eq!(
            inspection_file_name("shop-web-1"),
            "shop-web-1 inspect.json"
        );
        assert_eq!(inspection_file_name("a/b:1"), "a_b_1 inspect.json");
        assert!(is_response_name(&inspection_file_name("../..")));
        assert!(is_response_name(&inspection_file_name("")));
        assert!(!is_response_name("not-inspect.json"));
        assert_eq!(
            status_rows("HTTP/1.1 200 OK\na: b\n\nHTTP/1.1 500 in a body\n"),
            [0]
        );
        assert_eq!(
            status_rows("### a\nHTTP/1.1 200 OK\n\nx\n\n### b\nHTTP/1.1 404 Not Found\n"),
            [1, 6]
        );
    }

    #[test]
    fn the_popup_comes_by_itself_after_a_names_char_or_two_braces() {
        assert!(typed((Some('{'), Some('{'))));
        assert!(!typed((Some(' '), Some('{'))));
        assert!(typed((Some('{'), Some('$'))));
        assert!(typed((Some(' '), Some('G'))));
        assert!(typed((Some('n'), Some('/'))));
        assert!(!typed((Some(':'), Some(' '))));
        assert!(!typed((None, None)));
    }

    #[test]
    fn the_items_keep_their_order_and_say_where_a_name_is_from() {
        let mut variables = weep_http::env::Variables::default();
        variables.insert("base", serde_json::json!("http://h"), false);
        variables.insert("token", serde_json::json!("s3cret"), true);
        let text = "@own = 1\nGET {{";
        let c = candidates(edit::complete(text, text.chars().count(), Some(&variables)));
        assert_eq!(c[0].item.label, "base");
        assert_eq!(c[0].item.insert_text.as_deref(), Some("base}}"));
        assert_eq!(c[0].item.kind, Some(CompletionItemKind::VARIABLE));
        assert_eq!(
            c[0].item
                .label_details
                .as_ref()
                .unwrap()
                .description
                .as_deref(),
            Some("environment")
        );
        assert_eq!(c[2].item.label, "own");
        assert_eq!(c[0].replace, Some(15..15));
        // Names only: the private file's value is nowhere in the rows.
        assert!(!format!("{c:?}").contains("s3cret"));
    }

    #[test]
    fn the_status_item_names_the_environment() {
        assert_eq!(status_words(None, false).0, "No Environment");
        let (text, tooltip) = status_words(Some("dev"), false);
        assert_eq!(text, "dev");
        assert!(tooltip.starts_with("Requests run with the environment \"dev\""));
        let (text, tooltip) = status_words(Some("dev"), true);
        assert_eq!(text, "dev");
        assert!(tooltip.starts_with("No environment file") && tooltip.contains("\"dev\""));
    }

    #[test]
    fn an_environment_file_another_program_writes_is_seen() {
        let dir = tempfile::tempdir().unwrap();
        let folder = dir.path().join("api");
        std::fs::create_dir(&folder).unwrap();
        let file = folder.join("r.http");
        let look = || stamps(&file, dir.path());
        let seen = look();
        assert_eq!(seen.len(), 4);
        assert!(!changed(&seen));
        // One that comes, in a folder above; another content; one that goes.
        let public = dir.path().join(weep_http::env::PUBLIC);
        std::fs::write(&public, "{}").unwrap();
        assert!(changed(&seen));
        let seen = look();
        assert!(!changed(&seen));
        std::fs::write(&public, r#"{"dev": {}}"#).unwrap();
        assert!(changed(&seen));
        let seen = look();
        std::fs::remove_file(&public).unwrap();
        assert!(changed(&seen));
        // Another file of the folder is not looked at.
        let seen = look();
        std::fs::write(folder.join("package.json"), "{}").unwrap();
        assert!(!changed(&seen));
    }

    #[test]
    fn the_caret_anywhere_in_a_request_names_it() {
        let text = "# top\n### a\nGET http://h/1\nX: y\n\nbody\n\n### b\nGET http://h/2\n";
        let file = weep_http::parse(text);
        let at = |needle: &str| {
            let caret = text.find(needle).unwrap();
            request_at(&file, caret).map(|r| r.number)
        };
        assert_eq!(at("# top"), Some(1));
        assert_eq!(at("GET http://h/1"), Some(1));
        assert_eq!(at("body"), Some(1));
        // The second's separator is still the first's end.
        assert_eq!(at("### b"), Some(1));
        assert_eq!(at("GET http://h/2"), Some(2));
        assert_eq!(request_at(&file, text.len()).map(|r| r.number), Some(2));
        assert!(request_at(&weep_http::parse(""), 0).is_none());
    }

    #[test]
    fn only_a_file_written_here_is_deleted() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join(RESPONSES);
        let written = write_response(&base, "a response.http", "HTTP/1.1 200 OK\n").unwrap();
        let folder = written.parent().unwrap().to_path_buf();
        // The user's own file, opened by a path through the folder.
        let own = dir.path().join("own.http");
        std::fs::write(&own, "GET http://h\n").unwrap();
        let through = folder.join("..").join("..").join("own.http");
        assert!(through.starts_with(&base) && through.exists());
        assert!(!really_in(&through, &base) && really_in(&written, &base));
        assert!(!delete_response(&through) && own.exists());
        // Another file in the folder, and the document by another path.
        let other = folder.join("other.http");
        std::fs::write(&other, "x").unwrap();
        assert!(!delete_response(&other) && other.exists());
        let again = folder.join("..").join(folder.file_name().unwrap());
        assert!(!delete_response(&again.join("a response.http")) && written.exists());
        // The document itself goes, its folder only once it is empty.
        assert!(delete_response(&written) && !written.exists());
        assert!(folder.exists() && other.exists());
        // A second time there is nothing of WEEP's there.
        std::fs::write(&written, "the user's").unwrap();
        assert!(!delete_response(&written) && written.exists());
    }

    /// What made `a_start_deletes_what_a_killed_weep_left_and_nothing_else`
    /// fail now and then: a process started by
    /// another thread holds a copy of the locked file until its `exec`.
    #[test]
    fn the_making_lock_ends_with_its_holder_not_with_the_last_copy() {
        let dir = tempfile::tempdir().unwrap();
        let making = Making::now(dir.path()).unwrap();
        assert!(Making::now(dir.path()).is_none());
        let copy = making.0.try_clone().unwrap();
        drop(making);
        assert!(Making::now(dir.path()).is_some());
        assert!(Making::wait(dir.path()).is_some());
        drop(copy);
    }

    #[test]
    fn a_closed_response_is_not_reopened() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join(RESPONSES);
        let written = write_response(&base, "a response.http", "x").unwrap();
        assert!(is_written(&written) && reopens(written.clone(), None).is_none());
        let own = dir.path().join("own.http");
        assert_eq!(reopens(own.clone(), None).unwrap().path(), Some(&own));
        assert!(delete_response(&written) && !is_written(&written));
    }

    #[test]
    fn a_start_deletes_what_a_killed_weep_left_and_nothing_else() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().join(RESPONSES);
        let day = Duration::from_secs(24 * 60 * 60);
        // No folder yet: nothing is made either.
        sweep(&base, day);
        assert!(!base.exists());
        let shown = write_response(&base, "a response.http", "x").unwrap();
        // A killed WEEP's: marked, nobody holding the lock.
        let folder = |name: &str, marked: bool| {
            let folder = base.join(name);
            std::fs::create_dir(&folder).unwrap();
            std::fs::write(folder.join("b response.http"), "x").unwrap();
            if marked {
                std::fs::write(folder.join(IN_USE), "").unwrap();
            }
            folder
        };
        let left = folder("1-1", true);
        let mixed = folder("1-2", true);
        std::fs::write(mixed.join("notes.txt"), "x").unwrap();
        let older_weep = folder("1-3", false);
        let foreign = folder("mine", true);
        sweep(&base, day);
        assert!(shown.exists());
        assert!(!left.exists());
        assert!(mixed.join("notes.txt").exists() && !mixed.join("b response.http").exists());
        assert!(older_weep.exists() && foreign.join("b response.http").exists());
        // Unmarked and old enough.
        sweep(&base, Duration::ZERO);
        assert!(!older_weep.exists() && shown.exists() && foreign.exists());
        // A link in the cache is not followed out of it.
        #[cfg(unix)]
        {
            let own = dir.path().join("own");
            std::fs::create_dir(&own).unwrap();
            std::fs::write(own.join("response.http"), "x").unwrap();
            std::os::unix::fs::symlink(&own, base.join("2-1")).unwrap();
            sweep(&base, Duration::ZERO);
            assert!(own.join("response.http").exists());
        }
        // The tab closed: the document goes with its folder and mark.
        assert!(delete_response(&shown) && !shown.parent().unwrap().exists());
    }

    #[test]
    fn each_response_has_a_folder_of_its_own() {
        let dir = tempfile::tempdir().unwrap();
        // What another process of this id left is not written into.
        let next = RESPONSE.load(Ordering::SeqCst);
        for number in next..next + 50 {
            let left = dir.path().join(format!("{}-{number}", std::process::id()));
            std::fs::create_dir(&left).unwrap();
            std::fs::write(left.join("a.http"), "left").unwrap();
        }
        // Two windows at once.
        let write = |text: &'static str| {
            let base = dir.path().to_path_buf();
            std::thread::spawn(move || {
                (0..20)
                    .map(|_| write_response(&base, "a.http", text).unwrap())
                    .collect::<Vec<_>>()
            })
        };
        let (one, two) = (write("one"), write("two"));
        let (one, two) = (one.join().unwrap(), two.join().unwrap());
        for (paths, text) in [(&one, "one"), (&two, "two")] {
            for path in paths {
                assert_eq!(std::fs::read_to_string(path).unwrap(), text);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let mode = |p: &Path| p.metadata().unwrap().permissions().mode() & 0o777;
                    assert_eq!((mode(path), mode(path.parent().unwrap())), (0o600, 0o700));
                }
                assert!(delete_response(path) && !path.parent().unwrap().exists());
            }
        }
    }

    #[test]
    fn the_request_files_of_a_start_are_those_of_all_its_steps() {
        let root = Path::new("/w");
        let step = |value: serde_json::Value| {
            let config: RunConfig = serde_json::from_value(value).unwrap();
            crate::run_tool::RunStep {
                name: config.name.clone(),
                kind: config.kind.clone(),
                command: config.command(root, None).unwrap(),
            }
        };
        let http =
            |file: &str| step(serde_json::json!({"type": "weep.http", "name": file, "file": file}));
        let other = step(serde_json::json!({
            "type": "command", "name": "x", "program": "echo", "args": ["--file", "c.http"],
        }));
        assert_eq!(
            request_files(&[http("b.http"), other, http("a.http"), http("b.http")]),
            [root.join("a.http"), root.join("b.http")]
        );
        assert!(request_files(&[]).is_empty());
        // With an environment, the files its values may be in are written
        // too, those of the folders up to the root.
        let chosen = step(serde_json::json!({
            "type": "weep.http", "name": "c", "file": "api/c.http", "environmentName": "dev",
        }));
        assert_eq!(
            request_files(&[chosen]),
            [
                root.join("api/c.http"),
                root.join("api/http-client.env.json"),
                root.join("api/http-client.private.env.json"),
                root.join("http-client.env.json"),
                root.join("http-client.private.env.json"),
            ]
        );
    }
}
