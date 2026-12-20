//! A pack's parts behind the native tools' seams (`docs/plugins.md`,
//! "Seams"): its test runners as weep-run's [`External`] runners, its
//! build tool as weep-cargo's [`build::External`], its manifest help as
//! weep-crates' [`Helper`]. Each is registered by the name a language row
//! gives it, `<pack-id>:<name>`, so the app finds it as it finds a native
//! one ([`register`]); [`Registered::unregister`] takes them away when the
//! pack goes.
//!
//! A pack is called through a lock ([`Shared`]): a reader of a run, a
//! project's read on a worker thread and a manifest's survey may ask it at
//! once, and each call waits for the one before.
//!
//! **Roots per call.** One instance serves every workspace that uses the
//! pack (the registries are the process's, by name), so its roots are not
//! the instance's: [`Roots`] holds each using workspace's roots, set by the
//! app, and each call is given those of the workspace its folder or file is
//! in (the deepest root that holds it), set on the instance under the lock
//! for that call alone. A call about a place in no workspace gets none, so
//! `readWorkspace` reads nothing there. Confinement and budgets are the
//! host's as for any call.

use crate::{world, Pack};
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use weep_cargo::build::{self, Words};
use weep_cargo::BuildTool;
use weep_crates::complete::Item;
use weep_crates::survey::{Annotation, Finding, Severity, Survey};
use weep_crates::{Completion, Edit, Help, Helper, Network, Plan};
use weep_run::testing::{
    self, Assertion, Comparison, External, Failure, Location, Outcome, Reader, Runner, Stream,
    Suite, Summary, TestEvent,
};

/// A loaded pack as the seams hold it.
pub type Shared = Arc<Mutex<Pack>>;

fn lock(pack: &Shared) -> MutexGuard<'_, Pack> {
    pack.lock().unwrap_or_else(|e| e.into_inner())
}

/// The pack locked for a call with `roots`.
fn lock_with(pack: &Shared, roots: Vec<PathBuf>) -> MutexGuard<'_, Pack> {
    let mut p = lock(pack);
    p.set_roots(roots);
    p
}

/// The roots of the workspaces that use a pack behind the seams, each
/// workspace's under a key of the app's (see the module's "Roots per
/// call").
#[derive(Clone, Debug, Default)]
pub struct Roots(Arc<Mutex<Vec<KeyedRoots>>>);

/// A workspace's key and its roots.
type KeyedRoots = (u64, Vec<PathBuf>);

impl Roots {
    fn all(&self) -> MutexGuard<'_, Vec<KeyedRoots>> {
        self.0.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Workspace `key` uses the pack, with these roots.
    pub fn set(&self, key: u64, roots: Vec<PathBuf>) {
        let mut all = self.all();
        all.retain(|(k, _)| *k != key);
        all.push((key, roots));
    }

    /// Workspace `key` no longer uses it.
    pub fn remove(&self, key: u64) {
        self.all().retain(|(k, _)| *k != key);
    }

    /// Whether no workspace uses it.
    pub fn is_empty(&self) -> bool {
        self.all().is_empty()
    }

    /// The roots of the workspace that `path` (a folder or a file, as a
    /// seam's call names it) is in: the one with the deepest root holding
    /// it, links resolved on both sides. None when no workspace holds it.
    pub fn for_path(&self, path: &Path) -> Vec<PathBuf> {
        if path.as_os_str().is_empty() {
            return Vec::new();
        }
        let path = real(path);
        let all = self.all();
        all.iter()
            .filter_map(|(_, roots)| {
                let depth = roots
                    .iter()
                    .filter(|r| path.starts_with(real(r)))
                    .map(|r| r.components().count())
                    .max()?;
                Some((depth, roots))
            })
            .max_by_key(|(depth, _)| *depth)
            .map(|(_, roots)| roots.clone())
            .unwrap_or_default()
    }
}

/// The name a seam knows a pack's part by: `<pack-id>:<name>`.
pub fn part_name(pack: &str, name: &str) -> String {
    format!("{pack}:{name}")
}

// ---- test runners -------------------------------------------------------------

/// A pack's test runner `dialect` (one of [`Pack::dialects`]).
pub struct PackRunner {
    pack: Shared,
    dialect: String,
    roots: Roots,
}

impl PackRunner {
    pub fn new(pack: Shared, dialect: &str) -> PackRunner {
        PackRunner::with_roots(pack, dialect, Roots::default())
    }

    /// A runner whose runs read the workspace their folder is in.
    pub fn with_roots(pack: Shared, dialect: &str, roots: Roots) -> PackRunner {
        PackRunner {
            pack,
            dialect: dialect.to_string(),
            roots,
        }
    }

    /// The runner `<pack-id>:<dialect>` the Tests tool follows.
    pub fn runner(pack: &Shared, dialect: &str) -> Runner {
        PackRunner::runner_in(pack, dialect, &Roots::default())
    }

    fn runner_in(pack: &Shared, dialect: &str, roots: &Roots) -> Runner {
        let id = part_name(lock(pack).id(), dialect);
        let runner = PackRunner::with_roots(pack.clone(), dialect, roots.clone());
        Runner::external(&id, Arc::new(runner))
    }

    fn reader_with(&self, roots: Vec<PathBuf>) -> Result<Box<dyn Reader>, String> {
        let reader = lock_with(&self.pack, roots.clone()).reader(&self.dialect)?;
        Ok(Box::new(PackReader {
            pack: self.pack.clone(),
            reader: Some(reader),
            roots,
        }))
    }
}

impl External for PackRunner {
    fn reader(&self) -> Result<Box<dyn Reader>, String> {
        self.reader_with(Vec::new())
    }

    /// The run's folder names its workspace, whose roots each call gets.
    fn reader_in(&self, cwd: &Path) -> Result<Box<dyn Reader>, String> {
        self.reader_with(self.roots.for_path(cwd))
    }
}

/// One run's reader in the pack. Once a call fails (the pack ran past its
/// budget, or was started again) the run's lines go to the console.
struct PackReader {
    pack: Shared,
    reader: Option<crate::Reader>,
    /// The roots of the run's workspace, given to each call.
    roots: Vec<PathBuf>,
}

fn stopped(error: &str) -> TestEvent {
    TestEvent::Text {
        stream: Stream::Stderr,
        line: format!("The pack's test runner stopped reading: {error}"),
    }
}

impl Reader for PackReader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let text = || TestEvent::Text {
            stream,
            line: line.to_string(),
        };
        let Some(reader) = &self.reader else {
            return vec![text()];
        };
        let fed =
            lock_with(&self.pack, self.roots.clone()).feed(reader, world_stream(stream), line);
        match fed {
            Ok(events) => events.into_iter().map(event).collect(),
            Err(error) => {
                self.reader = None;
                vec![stopped(&error), text()]
            }
        }
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let Some(reader) = self.reader.take() else {
            return Vec::new();
        };
        match lock_with(&self.pack, self.roots.clone()).finish(reader) {
            Ok(events) => events.into_iter().map(event).collect(),
            Err(error) => vec![stopped(&error)],
        }
    }
}

impl Drop for PackReader {
    /// A run dropped before its end: the pack's reader goes too.
    fn drop(&mut self) {
        if let Some(reader) = self.reader.take() {
            if let Ok(mut pack) = self.pack.try_lock() {
                let _ = pack.finish(reader);
            }
        }
    }
}

fn world_stream(stream: Stream) -> world::Stream {
    match stream {
        Stream::Stdout => world::Stream::Stdout,
        Stream::Stderr => world::Stream::Stderr,
    }
}

fn native_stream(stream: world::Stream) -> Stream {
    match stream {
        world::Stream::Stdout => Stream::Stdout,
        world::Stream::Stderr => Stream::Stderr,
    }
}

fn ms(ms: Option<u64>) -> Option<std::time::Duration> {
    ms.map(std::time::Duration::from_millis)
}

fn outcome(outcome: world::Outcome) -> Outcome {
    match outcome {
        world::Outcome::Passed => Outcome::Passed,
        world::Outcome::Failed => Outcome::Failed,
        world::Outcome::Ignored => Outcome::Ignored,
    }
}

fn location(l: world::Location) -> Location {
    Location {
        path: l.path,
        line: l.line,
        column: l.column,
    }
}

fn failure(f: world::Failure) -> Failure {
    Failure {
        location: f.location.map(location),
        message: f.message,
        comparison: f.comparison.map(|c| Comparison {
            kind: match c.kind {
                world::Assertion::Eq => Assertion::Eq,
                world::Assertion::Ne => Assertion::Ne,
            },
            left: c.left,
            right: c.right,
            message: c.message,
        }),
    }
}

fn index(n: u32) -> usize {
    n as usize
}

/// One of the world's test events as the Tests tool's.
pub fn event(e: world::TestEvent) -> TestEvent {
    use world::TestEvent as W;
    match e {
        W::BuildFinished(success) => TestEvent::BuildFinished { success },
        W::Suite(s) => TestEvent::Suite {
            suite: index(s.suite),
            info: Suite {
                above: s.info.above,
                name: s.info.name,
                kind: Cow::Owned(s.info.kind),
                label: s.info.label,
                dir: s.info.dir.map(PathBuf::from),
            },
        },
        W::SuiteStarted(s) => TestEvent::SuiteStarted {
            suite: index(s.suite),
            test_count: index(s.test_count),
        },
        W::Discovered(d) => TestEvent::Discovered {
            suite: index(d.suite),
            name: d.name,
            ignored: d.ignored,
            message: d.message,
            location: d.location.map(location),
        },
        W::Started(t) => TestEvent::Started {
            suite: index(t.suite),
            name: t.name,
        },
        W::Finished(f) => TestEvent::Finished {
            suite: index(f.suite),
            name: f.name,
            outcome: outcome(f.outcome),
            duration: ms(f.duration_ms),
            output: f.output,
            message: f.message,
        },
        W::Output(o) => TestEvent::Output {
            suite: index(o.suite),
            name: o.name,
            text: o.text,
        },
        W::Failure(f) => TestEvent::Failure {
            suite: index(f.suite),
            name: f.name,
            failure: failure(f.failure),
        },
        W::Timeout(t) => TestEvent::Timeout {
            suite: index(t.suite),
            name: t.name,
        },
        W::Bench(b) => TestEvent::Bench {
            suite: index(b.suite),
            name: b.name,
            median: b.median,
            deviation: b.deviation,
            mib_per_second: b.mib_per_second,
        },
        W::SuiteFinished(s) => TestEvent::SuiteFinished {
            suite: index(s.suite),
            summary: Summary {
                passed: index(s.summary.passed),
                failed: index(s.summary.failed),
                ignored: index(s.summary.ignored),
                measured: index(s.summary.measured),
                filtered_out: index(s.summary.filtered_out),
                duration: ms(s.summary.duration_ms),
            },
            listed: s.listed,
        },
        W::Unreadable => TestEvent::Unreadable,
        W::Text(t) => TestEvent::Text {
            stream: native_stream(t.stream),
            line: t.line,
        },
    }
}

// ---- the build tool -----------------------------------------------------------

/// A pack's build tool: its manifests' file names (the language row's
/// `manifests`), the first found in a folder being the one read.
pub struct PackBuildTool {
    pack: Shared,
    manifests: Vec<String>,
    roots: Roots,
}

impl PackBuildTool {
    pub fn new(pack: Shared, manifests: &[&str]) -> PackBuildTool {
        PackBuildTool::with_roots(pack, manifests, Roots::default())
    }

    /// A build tool whose reads see the workspace the folder is in.
    pub fn with_roots(pack: Shared, manifests: &[&str], roots: Roots) -> PackBuildTool {
        PackBuildTool {
            pack,
            manifests: manifests.iter().map(|m| m.to_string()).collect(),
            roots,
        }
    }

    /// The build tool `<pack-id>:<name>`, called `title` in the tool.
    pub fn build_tool(pack: &Shared, name: &str, title: &str, manifests: &[&str]) -> BuildTool {
        PackBuildTool::build_tool_in(pack, name, title, manifests, &Roots::default())
    }

    fn build_tool_in(
        pack: &Shared,
        name: &str,
        title: &str,
        manifests: &[&str],
        roots: &Roots,
    ) -> BuildTool {
        let id = part_name(lock(pack).id(), name);
        let words = Words::named(title, manifests.first().copied().unwrap_or("manifest"));
        let tool = PackBuildTool::with_roots(pack.clone(), manifests, roots.clone());
        BuildTool::external(&id, words, Arc::new(tool))
    }
}

impl build::External for PackBuildTool {
    fn load(&self, dir: &Path) -> build::Loaded {
        let manifest = self
            .manifests
            .iter()
            .map(|name| dir.join(name))
            .find(|path| path.is_file())
            .ok_or_else(|| format!("no {} in {}", self.manifests.join(" or "), dir.display()))?;
        let text = std::fs::read_to_string(&manifest)
            .map_err(|e| format!("{}: {e}", manifest.display()))?;
        let nodes = lock_with(&self.pack, self.roots.for_path(dir)).project(&manifest, &text)?;
        Ok(Arc::new(PackProject {
            pack: self.pack.clone(),
            roots: self.roots.clone(),
            root: dir.to_path_buf(),
            manifest,
            nodes: nodes.into_iter().map(node).collect(),
        }))
    }
}

/// What a pack's build tool read at one manifest.
struct PackProject {
    pack: Shared,
    roots: Roots,
    root: PathBuf,
    manifest: PathBuf,
    nodes: Vec<build::Node>,
}

impl std::fmt::Debug for PackProject {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("PackProject")
            .field("manifest", &self.manifest)
            .finish_non_exhaustive()
    }
}

impl build::Project for PackProject {
    fn root(&self) -> &Path {
        &self.root
    }

    fn covers(&self, manifest: &Path) -> bool {
        manifest == self.manifest
    }

    fn tree(&self, _choices: &build::Choices) -> Vec<build::Node> {
        self.nodes.clone()
    }

    fn launch(&self, _choices: &build::Choices, node: &str, action: &str) -> Option<build::Launch> {
        let debug = build::find(&self.nodes, node)?
            .actions
            .iter()
            .find(|a| a.id == action)?
            .kind
            == build::ActionKind::Debug;
        let row = lock_with(&self.pack, self.roots.for_path(&self.root))
            .launch(&self.manifest, node, action)
            .ok()??;
        Some(build::Launch {
            row: serde_json::from_str(&row).ok()?,
            debug,
        })
    }
}

fn icon(icon: world::Icon) -> build::Icon {
    use world::Icon as W;
    match icon {
        W::Unit => build::Icon::Unit,
        W::Library => build::Icon::Library,
        W::Macro => build::Icon::Macro,
        W::Program => build::Icon::Program,
        W::Example => build::Icon::Example,
        W::Test => build::Icon::Test,
        W::Bench => build::Icon::Bench,
        W::BuildStep => build::Icon::BuildStep,
        W::Script => build::Icon::Script,
        W::Options => build::Icon::Options,
        W::Group => build::Icon::Group,
    }
}

/// A row of a pack's project as the build tool's tool's.
pub fn node(n: crate::Node) -> build::Node {
    build::Node {
        id: n.id,
        label: n.label,
        note: n.note,
        icon: n.icon.map(icon),
        tip: n.tip,
        file: n.file,
        actions: n
            .actions
            .into_iter()
            .map(|a| build::Action {
                id: Cow::Owned(a.id),
                kind: match a.kind {
                    world::ActionKind::Run => build::ActionKind::Run,
                    world::ActionKind::Debug => build::ActionKind::Debug,
                },
                label: a.label,
            })
            .collect(),
        check: n.check.map(|c| build::Check {
            on: c.on,
            can_toggle: c.can_toggle,
        }),
        children: n.children.into_iter().map(node).collect(),
    }
}

// ---- manifest help --------------------------------------------------------------

/// A pack's manifest help. It has no network and no lock file: the world
/// carries the manifest's text alone.
pub struct PackHelper {
    pack: Shared,
    roots: Roots,
}

impl PackHelper {
    pub fn new(pack: Shared) -> PackHelper {
        PackHelper::with_roots(pack, Roots::default())
    }

    /// A helper whose calls read the workspace the manifest is in.
    pub fn with_roots(pack: Shared, roots: Roots) -> PackHelper {
        PackHelper { pack, roots }
    }

    /// The help of the build tool `<pack-id>:<name>`.
    pub fn help(pack: &Shared, name: &str) -> Help {
        PackHelper::help_in(pack, name, &Roots::default())
    }

    fn help_in(pack: &Shared, name: &str, roots: &Roots) -> Help {
        let id = part_name(lock(pack).id(), name);
        let helper = PackHelper::with_roots(pack.clone(), roots.clone());
        Help::external(&id, Arc::new(helper))
    }
}

fn range(r: world::Range) -> std::ops::Range<usize> {
    index(r.start)..index(r.end)
}

impl Helper for PackHelper {
    fn survey(&self, text: &str, lock: Option<&str>, network: Network) -> Survey {
        self.survey_at(Path::new(""), Path::new(""), text, lock, network)
    }

    /// The world has no plan: every completion may be cut short, so
    /// typing on asks again; nothing is searched.
    fn plan(&self, _text: &str, _caret: usize) -> Option<Plan> {
        Some(Plan {
            incomplete: true,
            searches: false,
        })
    }

    fn complete(&self, text: &str, caret: usize, network: Network, search: bool) -> Completion {
        self.complete_at(Path::new(""), Path::new(""), text, caret, network, search)
    }

    fn survey_at(
        &self,
        manifest: &Path,
        _root: &Path,
        text: &str,
        _lock: Option<&str>,
        _network: Network,
    ) -> Survey {
        let roots = self.roots.for_path(manifest);
        let Ok(survey) = lock_with(&self.pack, roots).survey(manifest, text) else {
            return Survey::default();
        };
        Survey {
            hints: survey
                .hints
                .into_iter()
                .map(|h| Annotation {
                    offset: index(h.offset),
                    label: h.label,
                })
                .collect(),
            findings: survey
                .findings
                .into_iter()
                .map(|f| Finding {
                    range: range(f.range),
                    message: f.message,
                    severity: match f.severity {
                        world::Severity::Error => Severity::Error,
                        world::Severity::Warning => Severity::Warning,
                    },
                    fix: f.fix.map(|fix| {
                        (
                            fix.title,
                            Edit {
                                range: range(fix.edit.range),
                                text: fix.edit.text,
                            },
                        )
                    }),
                })
                .collect(),
        }
    }

    fn complete_at(
        &self,
        manifest: &Path,
        _root: &Path,
        text: &str,
        caret: usize,
        _network: Network,
        _search: bool,
    ) -> Completion {
        let roots = self.roots.for_path(manifest);
        let Ok(completion) = lock_with(&self.pack, roots).complete(manifest, text, caret) else {
            return Completion::default();
        };
        Completion {
            typed: completion.typed,
            items: completion
                .items
                .into_iter()
                .map(|i| Item {
                    label: i.label,
                    insert: i.insert,
                    detail: i.detail,
                    replace: range(i.replace),
                    then_versions: false,
                })
                .collect(),
        }
    }
}

// ---- registration ---------------------------------------------------------------

/// The build tool a pack's rows name (`build_tool = "<pack-id>:<name>"`),
/// with the file names of its manifests and what the tool calls it.
#[derive(Clone, Debug)]
pub struct BuildToolRow {
    /// The row's name for it, `<pack-id>:<name>`.
    pub name: String,
    /// The tool's words for it (`Zig`).
    pub title: String,
    /// The row's `manifests`.
    pub manifests: Vec<String>,
}

/// What [`register`] put behind the seams, to take away when the pack goes.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Registered {
    pub runners: Vec<String>,
    pub build_tools: Vec<String>,
    pub helps: Vec<String>,
}

impl Registered {
    pub fn unregister(&self) {
        for id in &self.runners {
            testing::unregister(id);
        }
        for id in &self.build_tools {
            weep_cargo::unregister(id);
        }
        for id in &self.helps {
            weep_crates::help::unregister(id);
        }
    }
}

/// Puts a loaded pack's parts behind the seams: each of its test runners
/// as `<pack-id>:<dialect>`, and, for each build tool its rows name
/// (`<pack-id>:<name>`), its build tool and its manifest help where it
/// exports them. A row naming another pack's build tool is refused.
pub fn register(pack: &Shared, build_tools: &[BuildToolRow]) -> Result<Registered, String> {
    register_in(pack, build_tools, &Roots::default())
}

/// [`register`], each part's calls given the roots of the workspace (of
/// `roots`) their place is in.
pub fn register_in(
    pack: &Shared,
    build_tools: &[BuildToolRow],
    roots: &Roots,
) -> Result<Registered, String> {
    let (id, dialects, has_build, has_help) = {
        let p = lock(pack);
        (
            p.id().to_string(),
            p.dialects().to_vec(),
            p.has_build_tool(),
            p.has_manifest_help(),
        )
    };
    let mut done = Registered::default();
    let result = (|| {
        for dialect in &dialects {
            testing::register(PackRunner::runner_in(pack, dialect, roots))?;
            done.runners.push(part_name(&id, dialect));
        }
        for row in build_tools {
            let name = row
                .name
                .strip_prefix(&format!("{id}:"))
                .filter(|n| !n.is_empty())
                .ok_or_else(|| format!("the build tool `{}` is not the pack {id}'s", row.name))?;
            let manifests: Vec<&str> = row.manifests.iter().map(String::as_str).collect();
            if has_build {
                weep_cargo::register(PackBuildTool::build_tool_in(
                    pack, name, &row.title, &manifests, roots,
                ))?;
                done.build_tools.push(row.name.clone());
            }
            if has_help {
                weep_crates::help::register(PackHelper::help_in(pack, name, roots))?;
                done.helps.push(row.name.clone());
            }
        }
        Ok(())
    })();
    match result {
        Ok(()) => Ok(done),
        Err(e) => {
            done.unregister();
            Err(e)
        }
    }
}

/// `path` with its links resolved, as far as it exists: a file not yet
/// written (a manifest being typed) is its nearest existing folder's real
/// path with the rest put back, so it is still under its root where the
/// real path is spelled otherwise (Windows' `\\?\C:\`, macOS'
/// `/private/var`).
fn real(path: &Path) -> PathBuf {
    if let Ok(real) = path.canonicalize() {
        return real;
    }
    let mut rest = Vec::new();
    let mut folder = path;
    while let Some(parent) = folder.parent() {
        rest.push(folder.file_name());
        if let Ok(mut real) = parent.canonicalize() {
            for name in rest.iter().rev() {
                match name {
                    Some(name) => real.push(name),
                    // A `..` or the like: the path as it was given.
                    None => return path.to_path_buf(),
                }
            }
            return real;
        }
        folder = parent;
    }
    path.to_path_buf()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_place_not_yet_written_is_under_its_folders_real_path() {
        let dir = tempfile::tempdir().unwrap();
        let outer = dir.path().canonicalize().unwrap();
        let roots = Roots::default();
        roots.set(1, vec![outer.clone()]);
        // Named through the folder as given, which may not be its real
        // spelling (a link on macOS, `\\?\` on Windows).
        let missing = dir.path().join("new").join("tasks.txt");
        assert_eq!(real(&missing), outer.join("new").join("tasks.txt"));
        assert_eq!(roots.for_path(&missing), [outer]);
    }

    #[test]
    fn a_place_gets_the_roots_of_the_deepest_workspace_that_holds_it() {
        let dir = tempfile::tempdir().unwrap();
        let outer = dir.path().canonicalize().unwrap();
        let inner = outer.join("inner");
        let other = outer.join("other");
        std::fs::create_dir_all(inner.join("src")).unwrap();
        std::fs::create_dir_all(&other).unwrap();
        let roots = Roots::default();
        assert!(roots.is_empty());
        // A workspace of two roots, and one opened inside it.
        roots.set(1, vec![outer.clone(), other.clone()]);
        roots.set(2, vec![inner.clone()]);
        assert_eq!(
            roots.for_path(&inner.join("src")),
            std::slice::from_ref(&inner)
        );
        assert_eq!(roots.for_path(&other), [outer.clone(), other.clone()]);
        assert_eq!(
            roots.for_path(&outer.join("x.txt")),
            [outer.clone(), other.clone()]
        );
        assert!(roots.for_path(Path::new("/nowhere/at/all")).is_empty());
        assert!(roots.for_path(Path::new("")).is_empty());
        // Set again: replaced, not added.
        roots.set(2, vec![other.clone()]);
        assert_eq!(
            roots.for_path(&inner.join("src")),
            [outer.clone(), other.clone()]
        );
        roots.remove(1);
        roots.remove(2);
        assert!(roots.is_empty() && roots.for_path(&inner).is_empty());
    }
}
