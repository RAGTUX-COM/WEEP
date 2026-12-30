//! The files the servers watch through WEEP (`Server::watched_files`:
//! Tailwind's, C#'s, Python's, Java's, Go's), no server named. A server registers
//! watchers (`workspace/didChangeWatchedFiles`) and is told of what they
//! name, so it needs no watcher of its own. What WEEP sees, and tells:
//!
//! - a file created, deleted or renamed where the index walks: the index's
//!   difference (`Workspace::files_indexed_again`);
//! - a file saved or reloaded in WEEP: at once (`frameworks_saved`);
//! - a file of the index whose content another program changed, and a file
//!   a server names exactly though the index leaves it out (git-ignored, as
//!   `obj/project.assets.json`), with the files its watchers name in that
//!   file's folder (what a build generates): a look on the disk poll
//!   (`weep_search::followed`), off the main thread.
//!
//! A Gradle file another program changed is not told: JDT LS would run the
//! build's scripts. It waits for the click on Reload Projects
//! (`pack::waits_for_reload`, `Workspace::projects_wait`).
//!
//! **Only the workspace is followed.** A watcher on a folder outside it (an
//! SDK, a package cache) is taken and dropped ([`Watchers::new`]); no
//! folder is walked or looked at because a server asked.

use super::*;
use std::collections::{BTreeSet, HashSet};
use std::time::{Instant, SystemTime};
use weep_format::find::Glob;
use weep_search::files::FileIndex;
use weep_search::followed::{next_look, FileChange, FileStamp, FileStamps, Followed};

/// The `workspace/didChangeWatchedFiles` kinds.
pub(super) const CREATED: u32 = 1;
pub(super) const CHANGED: u32 = 2;
pub(super) const DELETED: u32 = 3;

/// The bit of a watcher's `kind` for a change.
fn bit(kind: u32) -> u8 {
    match kind {
        CREATED => 1,
        CHANGED => 2,
        _ => 4,
    }
}

/// The watchers a server registered for `workspace/didChangeWatchedFiles`,
/// compiled: which changes in the workspace it asked to hear of.
#[derive(Debug, Default)]
pub(super) struct Watchers {
    /// Patterns against the whole path.
    globs: Vec<(Glob, u8)>,
    /// Patterns against the path under a folder, by that folder.
    under: HashMap<PathBuf, Vec<(Glob, u8)>>,
    /// Files named one by one.
    files: HashMap<PathBuf, u8>,
    /// The projects of a server that is told what to load and names none of
    /// their files one by one (roslyn-ls 5.13: `**/*.json` under a project,
    /// where 5.8 names its `project.assets.json`).
    loose: Option<&'static weep_lang::OpenProjects>,
}

impl Watchers {
    /// `watchers` as far as they concern `root`: a folder that neither
    /// lies in it nor holds it, and a file outside it, are left out.
    pub(super) fn new<'a>(
        root: &Path,
        watchers: impl IntoIterator<Item = &'a lsp::FileSystemWatcher>,
    ) -> Watchers {
        let mut found = Watchers::default();
        // A server names the same few patterns under every project.
        let mut compiled: HashMap<&str, Option<Glob>> = HashMap::new();
        for w in watchers {
            // Create, change and delete when it names none.
            let kinds = w.kind.map_or(7, |k| k.bits());
            let (base, pattern) = match &w.glob_pattern {
                lsp::GlobPattern::String(p) => (None, p.as_str()),
                lsp::GlobPattern::Relative(r) => {
                    let base = match &r.base_uri {
                        lsp::OneOf::Left(folder) => &folder.uri,
                        lsp::OneOf::Right(uri) => uri,
                    };
                    let Some(base) = weep_lsp::path(base) else {
                        continue;
                    };
                    if !base.starts_with(root) && !root.starts_with(&base) {
                        continue;
                    }
                    (Some(base), r.pattern.as_str())
                }
            };
            if !pattern.contains(['*', '?', '[', '{']) {
                let file = base
                    .as_ref()
                    .map_or(PathBuf::from(pattern), |b| b.join(pattern));
                if file.starts_with(root) {
                    *found.files.entry(file).or_default() |= kinds;
                }
                if base.is_some() {
                    continue;
                }
            }
            let Some(glob) = compiled
                .entry(pattern)
                .or_insert_with(|| Glob::new(pattern))
                .clone()
            else {
                continue;
            };
            match base {
                None => found.globs.push((glob, kinds)),
                Some(base) => found.under.entry(base).or_default().push((glob, kinds)),
            }
        }
        found
    }

    /// These watchers of a server whose program is told the projects
    /// `opens` names.
    fn of_projects(mut self, opens: Option<&'static weep_lang::OpenProjects>) -> Watchers {
        self.loose = opens.filter(|_| self.files.is_empty());
        self
    }

    /// The files a restore writes for `project` that a server of loose
    /// patterns asked to hear of: followed as if it had named them.
    fn restored(&self, project: &Path) -> Vec<PathBuf> {
        let is_project = |open: &weep_lang::OpenProjects| {
            let name = project.file_name().and_then(|n| n.to_str());
            name.is_some_and(|n| open.projects.iter().any(|p| weep_lang::matches_name(p, n)))
        };
        if !self.loose.is_some_and(is_project) {
            return Vec::new();
        }
        let files = weep_run::dotnet::restore_files(project);
        files
            .into_iter()
            .filter(|f| self.take(f, CREATED))
            .collect()
    }

    /// Whether a change of `kind` ([`CREATED`], [`CHANGED`], [`DELETED`])
    /// to `path` is one a watcher asked for: a string pattern against the
    /// whole path, a relative one against the path under its base.
    pub(super) fn take(&self, path: &Path, kind: u32) -> bool {
        let bit = bit(kind);
        let take = |globs: &[(Glob, u8)], base: &Path| {
            globs
                .iter()
                .any(|(glob, kinds)| kinds & bit != 0 && glob.matches(base, path))
        };
        self.files.get(path).is_some_and(|kinds| kinds & bit != 0)
            || take(&self.globs, Path::new(""))
            || path
                .ancestors()
                .skip(1)
                .any(|base| self.under.get(base).is_some_and(|globs| take(globs, base)))
    }

    /// Whether `file` is named by itself, and so followed wherever in the
    /// workspace it lies.
    fn names(&self, file: &Path) -> bool {
        self.files.contains_key(file)
    }
}

/// The files to look at for `servers` (each its root and its watchers) in
/// a workspace whose index is `index`.
fn followed(index: &FileIndex, servers: &[(PathBuf, Arc<Watchers>)]) -> Followed {
    let wanted = |path: &Path| {
        servers
            .iter()
            .any(|(root, w)| path.starts_with(root) && w.take(path, CHANGED))
    };
    let mut entries = HashSet::new();
    let mut folders_indexed = HashSet::new();
    let mut listed = Vec::new();
    for entry in index.entries() {
        let path = index.absolute(entry);
        for dir in path.ancestors().skip(1) {
            if !folders_indexed.insert(dir.to_path_buf()) {
                break;
            }
        }
        if wanted(&path) {
            listed.push(path.clone());
        }
        entries.insert(path);
    }
    let named: BTreeSet<PathBuf> = servers
        .iter()
        .flat_map(|(_, w)| w.files.keys())
        .filter(|f| !entries.contains(*f))
        .cloned()
        .chain(servers.iter().flat_map(|(root, w)| {
            let projects = listed.iter().filter(move |p| p.starts_with(root));
            projects.flat_map(|p| w.restored(p))
        }))
        .collect();
    // The folders of those files the index does not walk, the outermost of
    // them alone (`obj`, not `obj/Debug/net10.0` too). Sorted, a folder
    // comes before what is in it.
    let beside: BTreeSet<&Path> = named
        .iter()
        .filter_map(|f| f.parent())
        .filter(|d| !folders_indexed.contains(*d))
        .collect();
    let mut folders: Vec<PathBuf> = Vec::new();
    for dir in beside {
        if !folders.last().is_some_and(|outer| dir.starts_with(outer)) {
            folders.push(dir.to_path_buf());
        }
    }
    Followed {
        listed,
        named,
        folders,
    }
}

/// What the workspace keeps of the files followed.
pub(super) struct WatchState {
    /// The files as last looked at, `None` while a look has them.
    stamps: Option<FileStamps>,
    followed: Arc<Followed>,
    /// What `followed` was made for: the index's number, and each server's
    /// process and its registrations' number.
    made_for: (u64, Vec<(u32, u64)>),
    /// The index's number and when the servers were told of what it gained.
    index: (u64, SystemTime),
    /// When the last look began.
    looked: Option<SystemTime>,
    due: Instant,
    /// The files saved in WEEP and told at once, as they were then: a look
    /// that finds them so says nothing.
    told: HashMap<PathBuf, FileStamp>,
}

impl Default for WatchState {
    fn default() -> Self {
        WatchState {
            stamps: Some(FileStamps::default()),
            followed: Default::default(),
            made_for: Default::default(),
            index: (0, SystemTime::now()),
            looked: None,
            due: Instant::now(),
            told: HashMap::new(),
        }
    }
}

/// Of `events`, just told to a server, the files `open` on it that came
/// back: told deleted before (kept in `gone`), created now.
fn came_back(
    gone: &mut HashSet<PathBuf>,
    open: impl Fn(&Path) -> bool,
    events: &[(PathBuf, u32)],
) -> Vec<PathBuf> {
    let mut back = Vec::new();
    for (path, kind) in events {
        match *kind {
            DELETED if open(path) => {
                gone.insert(path.clone());
            }
            CREATED if gone.remove(path) && open(path) => back.push(path.clone()),
            _ => {}
        }
    }
    back
}

/// What the index gained and lost.
fn index_changes(before: &FileIndex, after: &FileIndex) -> Vec<(PathBuf, u32)> {
    let old: HashSet<&String> = before.entries().iter().collect();
    let new: HashSet<&String> = after.entries().iter().collect();
    let created = after.entries().iter().filter(|f| !old.contains(f));
    let deleted = before.entries().iter().filter(|f| !new.contains(f));
    created
        .map(|f| (after.absolute(f), CREATED))
        .chain(deleted.map(|f| (before.absolute(f), DELETED)))
        .collect()
}

impl Workspace {
    /// Whether a running server is told of files.
    fn files_are_watched(&self) -> bool {
        self.smart
            .servers
            .iter()
            .any(|s| !s.exited && s.row.watched_files)
    }

    /// The index was built again: what it gained and lost, read off the
    /// main thread, goes to the servers that watch files.
    pub(super) fn files_indexed_again(&mut self, before: &Arc<FileIndex>, cx: &mut Context<Self>) {
        self.smart.watched.index.0 += 1;
        self.smart.watched.index.1 = SystemTime::now();
        if !self.files_are_watched() || before.entries().is_empty() {
            return;
        }
        let (before, after) = (before.clone(), self.file_index.clone());
        cx.spawn(async move |this, cx| {
            let changes = cx
                .background_spawn(async move { index_changes(&before, &after) })
                .await;
            let _ = this.update(cx, |this, cx| {
                this.smart.watched.index.1 = SystemTime::now();
                this.files_watched(changes, cx)
            });
        })
        .detach();
    }

    /// `path` was saved, or read again from the disk: told now, and not
    /// again by the look that finds it written.
    pub(super) fn watched_file_saved(&mut self, path: &Path, cx: &mut Context<Self>) {
        if !self.files_are_watched() {
            return;
        }
        if let Some(stamp) = FileStamp::read(path) {
            self.smart.watched.told.insert(path.to_path_buf(), stamp);
        }
        self.files_watched(vec![(path.to_path_buf(), CHANGED)], cx);
    }

    /// The watchers of the server at `ix`, compiled again when it
    /// registered others.
    fn watchers_of(&mut self, ix: usize) -> Arc<Watchers> {
        let server = &mut self.smart.servers[ix];
        let version = server.client.watchers_version();
        match &server.watchers {
            Some((made, watchers)) if *made == version => watchers.clone(),
            _ => {
                let made = Watchers::new(&server.root, server.client.file_watchers());
                let made = Arc::new(made.of_projects(server.opens));
                server.watchers = Some((version, made.clone()));
                made
            }
        }
    }

    /// Whether the server at `ix` hears of the restore of `project` by
    /// itself: it named one of the files a restore writes.
    pub(super) fn hears_of_restore(&mut self, ix: usize, project: &Path) -> bool {
        self.smart.servers[ix].row.watched_files && {
            let watchers = self.watchers_of(ix);
            weep_run::dotnet::restore_files(project)
                .iter()
                .any(|f| watchers.names(f))
                || !watchers.restored(project).is_empty()
        }
    }

    /// On the disk poll: a look at the files the servers' watchers name,
    /// when one is due and none is under way. Nothing is read while no
    /// server watches files through WEEP.
    pub(in crate::workspace) fn watch_files(&mut self, cx: &mut Context<Self>) {
        let watching: Vec<usize> = (0..self.smart.servers.len())
            .filter(|&ix| {
                let s = &self.smart.servers[ix];
                !s.exited && s.row.watched_files && s.client.watching_since().is_some()
            })
            .collect();
        if watching.is_empty() {
            if self.smart.watched.looked.is_some() && self.smart.watched.stamps.is_some() {
                let index = self.smart.watched.index;
                self.smart.watched = WatchState {
                    index,
                    ..Default::default()
                };
            }
            return;
        }
        if Instant::now() < self.smart.watched.due {
            return;
        }
        let Some(mut stamps) = self.smart.watched.stamps.take() else {
            return;
        };
        let servers: Vec<(PathBuf, Arc<Watchers>)> = watching
            .iter()
            .map(|&ix| (self.smart.servers[ix].root.clone(), self.watchers_of(ix)))
            .collect();
        let registered: Vec<(u32, u64)> = watching
            .iter()
            .map(|&ix| &self.smart.servers[ix].client)
            .map(|c| (c.pid(), c.watchers_version()))
            .collect();
        let state = &mut self.smart.watched;
        let first = watching
            .iter()
            .filter_map(|&ix| self.smart.servers[ix].client.watching_since())
            .min();
        // A file followed from now on is as the server read it when it asked
        // (or at the last look, which was before), or, for one new in the
        // index alone, when the server was told of it.
        let now = SystemTime::now();
        let named_since = state.looked.or(first).unwrap_or(now);
        let listed_since = if state.made_for.1 == registered {
            state.index.1
        } else {
            named_since
        };
        let made_for = (state.index.0, registered);
        let known = (state.made_for == made_for).then(|| state.followed.clone());
        let index = self.file_index.clone();
        cx.spawn(async move |this, cx| {
            let (stamps, what, changes, took) = cx
                .background_spawn(async move {
                    let start = Instant::now();
                    let what = known.unwrap_or_else(|| Arc::new(followed(&index, &servers)));
                    let wanted = |p: &Path| servers.iter().any(|(_, w)| w.take(p, CHANGED));
                    let changes = stamps.check(&what, wanted, listed_since, named_since);
                    (stamps, what, changes, start.elapsed())
                })
                .await;
            let _ = this.update(cx, |this, cx| {
                let state = &mut this.smart.watched;
                state.stamps = Some(stamps);
                state.followed = what;
                state.made_for = made_for;
                state.looked = Some(now);
                state.due = Instant::now() + next_look(took) - Duration::from_secs(1);
                let changes: Vec<(PathBuf, u32)> = changes
                    .into_iter()
                    .filter(|(path, _, stamp)| {
                        let told = state.told.remove(path);
                        told.is_none() || told != *stamp
                    })
                    .map(|(path, change, _)| {
                        let kind = match change {
                            FileChange::Created => CREATED,
                            FileChange::Changed => CHANGED,
                            FileChange::Deleted => DELETED,
                        };
                        (path, kind)
                    })
                    .collect();
                this.files_watched(changes, cx);
            });
        })
        .detach();
    }

    /// `workspace/didChangeWatchedFiles` to the servers that watch files,
    /// each for the files under its root its registered watchers name. A
    /// server whose colours follow its project (`Server::colours_again`)
    /// is asked for them again a while later, when it was told of a
    /// change: Tailwind's rebuilds its project on a style sheet's change
    /// and says nothing when done. An open file told deleted and now there
    /// again is closed and opened on it anew: JDT LS (1.58) drops its copy
    /// of a deleted file and would hear no edit of it from then on.
    fn files_watched(&mut self, changes: Vec<(PathBuf, u32)>, cx: &mut Context<Self>) {
        if changes.is_empty() {
            return;
        }
        let mut told = Vec::new();
        let mut back = Vec::new();
        let mut waits = false;
        for ix in 0..self.smart.servers.len() {
            if self.smart.servers[ix].exited || !self.smart.servers[ix].row.watched_files {
                continue;
            }
            let watchers = self.watchers_of(ix);
            let server = &mut self.smart.servers[ix];
            let taken: Vec<(PathBuf, u32)> = changes
                .iter()
                .filter(|(p, kind)| p.starts_with(&server.root) && watchers.take(p, *kind))
                .filter(|(p, _)| {
                    let wait = crate::pack::waits_for_reload(server.row, p)
                        && !crate::document::is_as_saved_here(p);
                    waits |= wait;
                    !wait
                })
                .cloned()
                .collect();
            // A new source a loose server would not take up: its project too.
            let projects = watchers.loose.map_or(Vec::new(), |open| {
                let created = taken.iter().filter(|(_, kind)| *kind == CREATED);
                let index = &self.file_index;
                let files = index.entries().iter().map(|rel| index.absolute(rel));
                weep_lsp::projects::projects_of_created(
                    open,
                    &server.root,
                    created.map(|(p, _)| p.as_path()),
                    files,
                )
            });
            let projects = projects
                .into_iter()
                .filter(|p| !taken.iter().any(|(t, _)| t == p))
                .map(|p| (p, CHANGED));
            let events: Vec<Value> = taken
                .iter()
                .cloned()
                .chain(projects)
                .filter_map(|(p, kind)| {
                    let uri = weep_lsp::uri(&p)?;
                    Some(serde_json::json!({ "uri": uri, "type": kind }))
                })
                .collect();
            if !events.is_empty() {
                server.client.notify_raw(
                    "workspace/didChangeWatchedFiles",
                    serde_json::json!({ "changes": events }),
                );
                told.push((ix, server.client.pid()));
                let open = &server.open;
                for path in came_back(&mut server.gone, |p| open.contains_key(p), &taken) {
                    back.push((ix, path));
                }
            }
        }
        if waits {
            self.projects_wait(cx);
        }
        for (ix, path) in back {
            if let Some(doc) = self.document_at(&path, cx) {
                self.close_on(ix, &path, cx);
                self.smart_document_opened(&doc, cx);
            }
        }
        for (ix, pid) in told {
            if !self.smart.servers[ix].row.colours_again.is_empty() {
                self.colours_after_a_rebuild(ix, pid, cx);
            }
            self.diagnostics_after_files_told(ix, cx);
        }
    }

    /// The diagnostics of the files open on the server at `ix` asked again,
    /// where it answers for them: another file changed. What it published
    /// for them by itself is dropped first: csharp-ls (0.24.0) publishes an
    /// open file again when another is deleted, and not when it is back, so
    /// the error would stay beside the answer that lacks it.
    fn diagnostics_after_files_told(&mut self, ix: usize, cx: &mut Context<Self>) {
        let server = &self.smart.servers[ix];
        if !weep_lsp::pull::pulls(&server.client) {
            return;
        }
        let open: Vec<PathBuf> = server.open.keys().cloned().collect();
        for path in open {
            if self.smart.servers[ix].published.contains_key(&path) {
                if let Some(uri) = weep_lsp::uri(&path) {
                    let none = lsp::PublishDiagnosticsParams {
                        uri,
                        diagnostics: Vec::new(),
                        version: None,
                    };
                    self.publish_diagnostics(ix, none, false, cx);
                }
            }
            self.request_pulled_diagnostics(&path, cx);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn watchers(json: Value) -> Watchers {
        let list: Vec<lsp::FileSystemWatcher> = serde_json::from_value(json).unwrap();
        let root = if cfg!(windows) { "C:/w" } else { "/w" };
        Watchers::new(Path::new(root), &list)
    }

    /// Tailwind's own first registration (its server's source: the
    /// configuration files, lock files, style sheets and `tsconfig`s
    /// anywhere), then a project's own files and a relative pattern.
    #[test]
    fn a_watched_file_is_one_a_watcher_names() {
        let w = watchers(serde_json::json!([
            {"globPattern": "**/{tailwind,tailwind.config,tailwind.*.config,tailwind.config.*}.{js,cjs,ts,mjs,mts,cts}"},
            {"globPattern": "**/{package-lock.json,yarn.lock,pnpm-lock.yaml}"},
            {"globPattern": "**/*.{css,scss,sass,less,pcss}"},
            {"globPattern": "**/{tsconfig,tsconfig.*,jsconfig,jsconfig.*}.json"},
        ]));
        let p = |s: &str| PathBuf::from(s);
        for yes in [
            "/w/src/app.css",
            "/w/a/b/theme.scss",
            "/w/tailwind.config.ts",
            "/w/web/tailwind.site.config.mjs",
            "/w/package-lock.json",
            "/w/tsconfig.app.json",
        ] {
            for kind in [CREATED, CHANGED, DELETED] {
                assert!(w.take(&p(yes), kind), "{yes}");
            }
        }
        for no in [
            "/w/src/main.ts",
            "/w/README.md",
            "/w/src/App.vue",
            "/w/package.json",
            "/w/src/app.css.map",
        ] {
            assert!(!w.take(&p(no), CHANGED), "{no}");
        }
        // A kind of its own: only changes.
        let changes = watchers(serde_json::json!([{"globPattern": "**/package.json", "kind": 2}]));
        assert!(changes.take(&p("/w/package.json"), CHANGED));
        assert!(!changes.take(&p("/w/package.json"), CREATED));
        assert!(!changes.take(&p("/w/package.json"), DELETED));
        // A relative pattern: under its base alone. On Windows a `file:`
        // URI is a path only with a drive, so the base and the files have one.
        let (base, drive) = if cfg!(windows) {
            ("file:///C:/w/app", "C:")
        } else {
            ("file:///w/app", "")
        };
        let relative = watchers(serde_json::json!([{
            "globPattern": {"baseUri": base, "pattern": "src/**/*.html"}
        }]));
        let d = |s: &str| PathBuf::from(format!("{drive}{s}"));
        assert!(relative.take(&d("/w/app/src/a/index.html"), CHANGED));
        assert!(!relative.take(&d("/w/other/src/index.html"), CHANGED));
        assert!(!relative.take(&d("/w/app/index.html"), CHANGED));
        // A project's own, as Tailwind 0.16 registers them: its style sheet
        // and folders by their whole path, each that path alone (as VS Code
        // reads a pattern without a wildcard).
        let project = watchers(serde_json::json!([
            {"globPattern": "/w/src/app.css"},
            {"globPattern": "/w/src"},
        ]));
        assert!(project.take(&p("/w/src/app.css"), CHANGED));
        assert!(project.take(&p("/w/src"), DELETED));
        assert!(!project.take(&p("/w/src/index.html"), CREATED));
        // None registered: nothing is sent.
        let none = watchers(serde_json::json!([]));
        assert!(!none.take(&p("/w/src/app.css"), CHANGED));
    }

    /// roslyn-ls' own registrations (5.7.0): its projects' sources by a
    /// pattern under each, its project files and what a restore and a build
    /// write by name, the SDK's and the package cache's by folder.
    #[test]
    fn only_the_workspace_of_what_a_server_names_is_followed() {
        let drive = if cfg!(windows) { "C:" } else { "" };
        let at = |base: &str, pattern: &str| {
            let base = format!("file://{}{base}", if drive.is_empty() { "" } else { "/C:" });
            serde_json::json!({"globPattern": {"baseUri": base, "pattern": pattern}})
        };
        let w = Arc::new(watchers(Value::Array(vec![
            at("/w/App", "**/*{.cs,.razor,.cshtml}"),
            at("/w/App", "App.csproj"),
            at("/w/App/obj", "project.assets.json"),
            at(
                "/w/App/obj/Debug/net10.0",
                "App.GeneratedMSBuildEditorConfig.editorconfig",
            ),
            at("/w/App/node_modules/x", "x.json"),
            at("/w/Top", "Top.csproj"),
            at("/nix/sdk/packs", "**/*.dll"),
            at("/home/me/.nuget/packages", "**/*.dll"),
            at("/nix/sdk/config", "level.globalconfig"),
            at("/", "**/*.sln"),
        ])));
        let p = |s: &str| PathBuf::from(format!("{drive}{s}"));
        assert!(w.take(&p("/w/App/Program.cs"), CREATED));
        assert!(w.take(&p("/w/App/obj/Debug/net10.0/a/Gen.cs"), CHANGED));
        assert!(!w.take(&p("/w/Lib/Shape.cs"), CHANGED));
        assert!(w.names(&p("/w/App/obj/project.assets.json")));
        // Outside the workspace: dropped, but for a folder that holds it.
        assert!(!w.take(&p("/nix/sdk/packs/a.dll"), CHANGED));
        assert!(!w.names(&p("/nix/sdk/config/level.globalconfig")));
        assert!(w.take(&p("/w/W.sln"), CHANGED));

        let index = FileIndex::of(
            &p("/w"),
            [
                "App/App.csproj",
                "App/Program.cs",
                "App/notes.txt",
                "Lib/Shape.cs",
            ],
        );
        let found = followed(&index, &[(p("/w"), w)]);
        assert_eq!(
            found.listed,
            [p("/w/App/App.csproj"), p("/w/App/Program.cs")]
        );
        assert_eq!(
            found.named.iter().cloned().collect::<Vec<_>>(),
            [
                p("/w/App/node_modules/x/x.json"),
                p("/w/App/obj/Debug/net10.0/App.GeneratedMSBuildEditorConfig.editorconfig"),
                p("/w/App/obj/project.assets.json"),
                p("/w/Top/Top.csproj"),
            ]
        );
        // Their folders the index does not walk, the outermost alone.
        assert_eq!(
            found.folders,
            [p("/w/App/node_modules/x"), p("/w/App/obj"), p("/w/Top")]
        );
        assert_eq!(followed(&index, &[]), Followed::default());
    }

    /// roslyn-ls 5.13's registration: what a restore writes is among its
    /// patterns, not named, and is followed all the same.
    #[test]
    fn a_restore_is_followed_for_a_server_that_names_no_file() {
        let drive = if cfg!(windows) { "C:" } else { "" };
        let p = |s: &str| PathBuf::from(format!("{drive}{s}"));
        let base = if cfg!(windows) {
            "file:///C:/w/App"
        } else {
            "file:///w/App"
        };
        let given = serde_json::json!([{"globPattern": {"baseUri": base,
            "pattern": "{**/*.csproj,**/*.cs,**/*.cshtml,**/*.razor,**/*.editorconfig,**/*.json}"}}]);
        let opens = weep_lang::server("roslyn").unwrap().programs[0]
            .open_projects
            .as_ref();
        let index = FileIndex::of(&p("/w"), ["App/App.csproj", "App/Program.cs"]);
        let assets = p("/w/App/obj/project.assets.json");
        let loose = Arc::new(watchers(given.clone()).of_projects(opens));
        assert!(loose.take(&p("/w/App/New.cs"), CREATED));
        let found = followed(&index, &[(p("/w"), loose)]);
        assert!(found.named.contains(&assets), "{found:?}");
        assert!(found.folders.contains(&p("/w/App/obj")), "{found:?}");
        // Not for a server that is told no projects.
        let other = Arc::new(watchers(given).of_projects(None));
        assert!(followed(&index, &[(p("/w"), other)]).named.is_empty());
        // One that names a file itself is as before.
        let names = watchers(serde_json::json!([{"globPattern": "/w/App/App.csproj"}]));
        if cfg!(unix) {
            assert!(names.of_projects(opens).loose.is_none());
        }
    }

    #[test]
    fn an_open_file_deleted_and_there_again_came_back() {
        let p = |s: &str| PathBuf::from(s);
        let open = |path: &Path| path != Path::new("/w/closed.java");
        let mut gone = HashSet::new();
        // New files, though open: nothing to open again.
        let created = [(p("/w/A.java"), CREATED), (p("/w/closed.java"), CREATED)];
        assert!(came_back(&mut gone, open, &created).is_empty());
        let deleted = [(p("/w/A.java"), DELETED), (p("/w/closed.java"), DELETED)];
        assert!(came_back(&mut gone, open, &deleted).is_empty());
        assert!(came_back(&mut gone, open, &[(p("/w/A.java"), CHANGED)]).is_empty());
        assert_eq!(came_back(&mut gone, open, &created), [p("/w/A.java")]);
        // Once.
        assert!(came_back(&mut gone, open, &created).is_empty());
        // Closed in between.
        came_back(&mut gone, open, &deleted);
        assert!(came_back(&mut gone, |_| false, &created).is_empty());
        assert!(gone.is_empty());
    }

    #[test]
    fn the_index_says_what_came_and_went() {
        let root = Path::new("/w");
        let before = FileIndex::of(root, ["a.cs", "b.cs"]);
        let after = FileIndex::of(root, ["b.cs", "c/d.cs"]);
        assert_eq!(
            index_changes(&before, &after),
            [
                (root.join("c").join("d.cs"), CREATED),
                (root.join("a.cs"), DELETED)
            ]
        );
        assert!(index_changes(&after, &after).is_empty());
    }
}
