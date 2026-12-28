//! What the Tests tool asks of a test runner, whatever the language (M12):
//! the seam every runner is behind. A runner is found by the name the
//! language table gives a `run.json` type (`weep_lang`), and hands back
//! only these shapes:
//!
//! - [`Runner`]: is this command a test run, the command the tool starts
//!   for it, what the machine offers ([`Prepared`]), the [`Plan`], the
//!   configuration that debugs one test.
//! - [`Plan`]: what to start, the [`Reader`] of its lines, how its tests
//!   read ([`Dialect`]), and the runs that follow from it: the failed
//!   tests alone, the same in another form, a listing.
//! - [`Reader`]: the run's lines as [`super::TestEvent`]s.
//! - [`Dialect`]: a test's name in parts for the tree's rows, why a
//!   failed test failed, what the two sides of a comparison are called.
//!
//! libtest's ([`super::command`], [`super::event`]) was the first; the
//! tests' line protocol (`lines.rs`) keeps the seam honest; the web
//! pack's four ([`super::web`]: Vitest, Jest, Mocha and Node's own) hang
//! on the `vitest`, `jest`, `mocha` and `node` rows; the Python pack's
//! ([`super::python`]: pytest and unittest) on `python-tests` rows; the
//! C# and F# pack's ([`super::dotnet`]: `dotnet test` through VSTest) on
//! `dotnet-test-experimental` rows; the Go pack's ([`super::go`]: `go test
//! -json`) on `go-test` rows; the Java and Kotlin pack's
//! ([`super::gradle`]: Gradle's test tasks through WEEP's init script;
//! [`super::surefire`]: Maven's Surefire) on `gradle` and `maven` rows.
//!
//! A runner may also be supplied at run time ([`register`]): an
//! [`External`] (a pack's component, through `weep-plugin`) reads the
//! lines of its rows' runs, and [`Runner::external`] makes it a runner
//! the Tests tool follows like a native one. Its name is
//! `<pack-id>:<name>` (`docs/plugins.md`, "Seams"); a native name cannot
//! be taken.

use super::event::{Stream, Suite, TestEvent};
use super::failure::{Comparison, Failure, Location};
use super::tree::TestTree;
use crate::config::{Command, RunConfig};
use std::any::Any;
use std::borrow::Cow;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, LazyLock, RwLock};

/// A function a seam holds: a native one, or one supplied at run time
/// that holds what it calls (a pack). Called as the function it is:
/// `(dialect.path)(name)`.
pub enum Func<F: ?Sized + 'static> {
    Static(&'static F),
    Shared(Arc<F>),
}

impl<F: ?Sized> Clone for Func<F> {
    fn clone(&self) -> Self {
        match self {
            Func::Static(f) => Func::Static(*f),
            Func::Shared(f) => Func::Shared(f.clone()),
        }
    }
}

impl<F: ?Sized> std::ops::Deref for Func<F> {
    type Target = F;
    fn deref(&self) -> &F {
        match self {
            Func::Static(f) => f,
            Func::Shared(f) => f,
        }
    }
}

impl<F: ?Sized> std::fmt::Debug for Func<F> {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(match self {
            Func::Static(_) => "Func::Static",
            Func::Shared(_) => "Func::Shared",
        })
    }
}

/// A test's name in parts ([`Dialect::path`]).
pub type NameRule = dyn Fn(&str) -> TestPath + Send + Sync;
/// Why a failed test failed ([`Dialect::failure`]).
pub type FailureRule = dyn Fn(&str, Option<&str>) -> Option<Failure> + Send + Sync;
/// A comparison's sides as a diff shows them ([`Dialect::texts`]).
pub type TextsRule = dyn Fn(&Comparison) -> (String, String) + Send + Sync;
/// A runner's plan for a prepared command ([`Runner::plan`]).
pub type PlanRule = dyn Fn(&Command, &Prepared) -> Option<Box<dyn Plan>> + Send + Sync;

/// The configuration that debugs one test, from a program that has to be
/// asked ([`Runner::debug_ask`]). Blocks, for a limited time; the flag set
/// gives it up. The error is what the tool says.
pub type DebugAsk = fn(&Command, &TestId, &AtomicBool) -> Result<RunConfig, String>;

/// A test's name in parts, for its row.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct TestPath {
    /// The rows between the suite's and the test's, outermost first
    /// (modules, `describe` blocks, a parent test).
    pub groups: Vec<String>,
    /// What the test's own row shows.
    pub leaf: String,
    /// Where the test stands, when its name says.
    pub location: Option<Location>,
    /// The tests this one may run inside, innermost first, each with what
    /// its row shows there: Go's subtest `TestArea/zero/edge` inside
    /// `TestArea/zero`, else inside `TestArea` as `zero/edge`. The first
    /// that is a test of the suite takes its row under its own, a test that
    /// is then also a container; with none, [`TestPath::groups`] and
    /// [`TestPath::leaf`] stand.
    pub within: Vec<(String, String)>,
}

impl TestPath {
    /// A name that is its own row, right under its suite.
    pub fn plain(name: &str) -> TestPath {
        TestPath {
            groups: Vec::new(),
            leaf: name.to_string(),
            location: None,
            within: Vec::new(),
        }
    }

    /// A name split at `separator`: the last part is the test's.
    pub fn split(name: &str, separator: &str) -> TestPath {
        let mut groups: Vec<String> = name.split(separator).map(str::to_string).collect();
        let leaf = groups.pop().unwrap_or_default();
        TestPath {
            groups,
            leaf,
            location: None,
            within: Vec::new(),
        }
    }
}

/// How a runner's tests read. A native runner's is a constant; one
/// supplied at run time owns its words and may hold what its rules call.
#[derive(Clone, Debug)]
pub struct Dialect {
    /// A test's name (the one its events carry and its filters take) in
    /// parts.
    pub path: Func<NameRule>,
    /// Why a failed test failed, from its output and the result's note:
    /// the place, the message, the two values of a comparison.
    pub failure: Func<FailureRule>,
    /// The two sides of a comparison as a diff shows them.
    pub texts: Func<TextsRule>,
    /// What the two sides are called (`left` and `right`, `expected` and
    /// `actual`).
    pub sides: (Cow<'static, str>, Cow<'static, str>),
    /// The unit of a benchmark's numbers (`ns/iter`).
    pub bench_unit: Cow<'static, str>,
}

fn no_failure(_: &str, _: Option<&str>) -> Option<Failure> {
    None
}

fn texts_as_given(c: &Comparison) -> (String, String) {
    (c.left.clone(), c.right.clone())
}

impl Dialect {
    /// Names as they are, failures without a place, a comparison's sides
    /// as given.
    pub const PLAIN: Dialect = Dialect {
        path: Func::Static(&TestPath::plain),
        failure: Func::Static(&no_failure),
        texts: Func::Static(&texts_as_given),
        sides: (Cow::Borrowed("left"), Cow::Borrowed("right")),
        bench_unit: Cow::Borrowed("ns/iter"),
    };

    /// What the two sides are called, as plain strings.
    pub fn side_names(&self) -> (&str, &str) {
        (&self.sides.0, &self.sides.1)
    }
}

/// A test of the tree as a plan takes it: for the rerun of the failed
/// ones, for a debug session of one.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TestId {
    pub suite: Suite,
    /// The name its events carried.
    pub name: String,
}

/// What the machine offers a runner's runs ([`Runner::setup`]), kept by
/// the app from one run to the next. Each runner's own: only the runner
/// that made it reads it.
#[derive(Clone)]
pub struct Prepared(Arc<dyn Any + Send + Sync>);

impl Prepared {
    pub fn new<T: Any + Send + Sync>(value: T) -> Prepared {
        Prepared(Arc::new(value))
    }

    /// For a runner that needs nothing of the machine.
    pub fn nothing() -> Prepared {
        Prepared::new(())
    }

    pub fn get<T: Any>(&self) -> Option<&T> {
        self.0.downcast_ref()
    }
}

impl std::fmt::Debug for Prepared {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("Prepared")
    }
}

/// A test, or a group of tests, as a source file's syntax tree shows it
/// (`describe` and `it` calls): what a run icon in the gutter stands for,
/// where no language server names the file's tests.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTest {
    /// A group of tests (`describe`), not one test.
    pub group: bool,
    /// Its titles, outermost first; the last is its own.
    pub titles: Vec<SourceTitle>,
}

/// One title of a [`SourceTest`].
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceTitle {
    /// As written in the source.
    pub text: String,
    /// A regular expression for the titles it has when run, where the
    /// source does not say them all (a template's values, a table's rows).
    pub pattern: Option<String>,
}

impl SourceTitle {
    /// A title that is the text written.
    pub fn exact(text: &str) -> SourceTitle {
        SourceTitle {
            text: text.to_string(),
            pattern: None,
        }
    }
}

/// The file a [`SourceTest`] was found in.
#[derive(Clone, Copy, Debug)]
pub struct SourceFile<'a> {
    pub path: &'a Path,
    /// The workspace's root.
    pub root: &'a Path,
    /// What the file imports (module names), which may name its runner.
    pub imports: &'a [String],
}

/// Reads the lines of one run.
pub trait Reader {
    /// The events of one line (without its newline).
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent>;
    /// The process ended: what was still waiting.
    fn finish(&mut self) -> Vec<TestEvent>;
}

/// A test run: the command to start and how to read it.
pub trait Plan: std::fmt::Debug {
    /// What to start ([`crate::Run::spawn`]).
    fn command(&self) -> &Command;
    /// The configuration's own command the plan was made from: what the
    /// console names.
    fn source(&self) -> &Command;
    /// A reader for this run's output.
    fn reader(&self) -> Box<dyn Reader>;
    /// How its tests read; the same for every plan of a runner.
    fn dialect(&self) -> Dialect;
    /// Whether a run of this plan can be followed by one of its failed
    /// tests alone.
    fn reruns_failed(&self) -> bool;
    /// The run of only `failed` ([`TestTree::failed`]); `None` without
    /// any, or where the runner cannot choose them.
    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>>;
    /// The same run in another form, with what to tell, when this one's
    /// results could not be read as `tree` has them
    /// ([`TestTree::unreadable`]).
    fn fallback(&self, tree: &TestTree) -> Option<(Box<dyn Plan>, String)>;
    /// The run that names this plan's tests without running them, each
    /// with its place in the source; `None` where the runner has none. It
    /// is started after a whole run whose build succeeded
    /// ([`TestEvent::BuildFinished`]).
    fn list(&self) -> Option<Box<dyn Plan>>;
    /// A copy.
    fn boxed(&self) -> Box<dyn Plan>;
}

/// A test runner, by the name the language table gives a `run.json` type
/// (`weep_lang::Language::test_runners`): what the Tests tool asks of
/// one, whatever the language. The native ones are constants; one
/// supplied at run time is made by [`Runner::external`].
#[derive(Clone, Debug)]
pub struct Runner {
    /// The table's name for it.
    pub id: Cow<'static, str>,
    /// Whether a configuration's resolved command runs tests in a way the
    /// Tests tool follows.
    pub is_test: fn(&Command) -> bool,
    /// Whether only the rows of its own run.json type go to it: it cannot
    /// tell a test run from a command (one supplied at run time says yes
    /// to every command), so a `command` row is never asked of it.
    pub own_rows_only: bool,
    /// The values of `weep.tests.runner` it knows, each with the words a
    /// list shows for it; the first is what it does without the setting.
    pub variants: &'static [(&'static str, &'static str)],
    /// The command the tool runs for a configuration's own: the tests'
    /// output left to the tool, and the variant `weep.tests.runner` names
    /// (the setting's value, if any) where the runner has it and it can
    /// run the command.
    pub prepare: fn(&Command, Option<&str>) -> Command,
    /// What the machine offers a run, asked once a window at the first
    /// one: WEEP's cache folder, the program WEEP itself is, and the
    /// command about to run. May start a process.
    pub setup: fn(Option<&Path>, Option<&Path>, &Command) -> Prepared,
    /// Whether the runner can run chosen tests alone at all: one that
    /// cannot is offered no Rerun Failed (the IDEs' trees have the button
    /// only for runners that filter). A plan of one that can may still
    /// refuse ([`Plan::reruns_failed`]: a run of benches).
    pub reruns_failed: bool,
    /// The plan for a prepared command; `None` when it runs no tests.
    pub plan: Func<PlanRule>,
    /// The configuration that debugs one test of the run whose own
    /// command is the given one; `None` where nothing is left to launch.
    /// Asked as the tool draws: starts nothing and does not wait.
    pub debug_one: fn(&Command, &TestId) -> Option<RunConfig>,
    /// The same, for a runner that must ask a program first (`ctest` for a
    /// test's command): on a worker thread, on the user's click alone.
    pub debug_ask: Option<DebugAsk>,
    /// Whether the tests the syntax tree finds in a source file are this
    /// runner's, and then the folder of the file's project. Reads the
    /// project's files (its manifest, the runner's configuration) and
    /// starts nothing; asked when a file opens or is saved, not at every
    /// edit. `None` also where the runner leaves the gutter to a
    /// language server.
    pub claims_source: fn(&SourceFile) -> Option<PathBuf>,
    /// The configurations that run tests found in a source file this
    /// runner claimed, in the project folder it gave: one for each of
    /// them in order (`None`: not run by itself). Reads nothing.
    pub from_source: fn(&SourceFile, &Path, &[SourceTest]) -> Vec<Option<RunConfig>>,
}

/// A test runner supplied at run time: what reads its rows' runs. The
/// supplying side of the seam, free of how it is supplied (`weep-plugin`
/// adapts a pack's component to it). [`Runner::external`] makes it a
/// [`Runner`]: the command runs as the row resolves it, its lines go to
/// [`External::reader`], and it has none of a native runner's extras
/// (variants, the machine's setup, rerun of the failed, a listing,
/// debugging one test, the gutter's tests).
pub trait External: Send + Sync {
    /// A reader for one run's lines; the error is said in the console.
    fn reader(&self) -> Result<Box<dyn Reader>, String>;
    /// A reader for one run's lines in the folder `cwd` (its row's
    /// working folder): what a pack's runner reads the workspace from.
    fn reader_in(&self, cwd: &std::path::Path) -> Result<Box<dyn Reader>, String> {
        let _ = cwd;
        self.reader()
    }
    /// How its tests read.
    fn dialect(&self) -> Dialect {
        Dialect::PLAIN
    }
}

impl Runner {
    /// The runner `id` (`<pack-id>:<name>`) of an [`External`].
    pub fn external(id: &str, external: Arc<dyn External>) -> Runner {
        Runner {
            id: Cow::Owned(id.to_string()),
            is_test: |_| true,
            own_rows_only: true,
            variants: &[],
            prepare: |command, _| command.clone(),
            setup: |_, _, _| Prepared::nothing(),
            reruns_failed: false,
            plan: Func::Shared(Arc::new(move |command: &Command, _: &Prepared| {
                Some(Box::new(ExternalPlan {
                    command: command.clone(),
                    external: external.clone(),
                }) as Box<dyn Plan>)
            })),
            debug_one: |_, _| None,
            debug_ask: None,
            claims_source: |_| None,
            from_source: |_, _, _| Vec::new(),
        }
    }
}

/// The plan of a runner supplied at run time: its row's command, read by
/// its [`External`].
#[derive(Clone)]
struct ExternalPlan {
    command: Command,
    external: Arc<dyn External>,
}

impl std::fmt::Debug for ExternalPlan {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("ExternalPlan")
            .field("command", &self.command)
            .finish_non_exhaustive()
    }
}

impl Plan for ExternalPlan {
    fn command(&self) -> &Command {
        &self.command
    }
    fn source(&self) -> &Command {
        &self.command
    }
    fn reader(&self) -> Box<dyn Reader> {
        match self.external.reader_in(&self.command.cwd) {
            Ok(reader) => reader,
            Err(message) => Box::new(Refused(Some(message))),
        }
    }
    fn dialect(&self) -> Dialect {
        self.external.dialect()
    }
    fn reruns_failed(&self) -> bool {
        false
    }
    fn rerun_failed(&self, _: &[TestId]) -> Option<Box<dyn Plan>> {
        None
    }
    fn fallback(&self, _: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        None
    }
    fn list(&self) -> Option<Box<dyn Plan>> {
        None
    }
    fn boxed(&self) -> Box<dyn Plan> {
        Box::new(self.clone())
    }
}

/// The reader of a run whose reader could not be made: it says why, once,
/// and leaves the lines to the console.
struct Refused(Option<String>);

impl Refused {
    fn said(&mut self, out: &mut Vec<TestEvent>) {
        if let Some(message) = self.0.take() {
            out.push(TestEvent::Text {
                stream: Stream::Stderr,
                line: format!("The test runner cannot read this run: {message}"),
            });
        }
    }
}

impl Reader for Refused {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.said(&mut out);
        out.push(TestEvent::Text {
            stream,
            line: line.to_string(),
        });
        out
    }
    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.said(&mut out);
        out
    }
}

/// The native runners, in the table's order.
fn natives() -> &'static [Arc<Runner>] {
    use super::cc::{CTEST, TEST_BINARY};
    use super::dotnet::DOTNET_TEST;
    use super::go::GO_TEST;
    use super::gradle::GRADLE_TEST;
    use super::python::PYTHON_TESTS;
    use super::surefire::SUREFIRE;
    use super::web::{JEST, MOCHA, NODE_TEST, VITEST};
    static NATIVES: LazyLock<Vec<Arc<Runner>>> = LazyLock::new(|| {
        #[cfg(not(test))]
        let natives = [
            super::command::LIBTEST,
            VITEST,
            JEST,
            MOCHA,
            NODE_TEST,
            TEST_BINARY,
            CTEST,
            PYTHON_TESTS,
            DOTNET_TEST,
            GO_TEST,
            GRADLE_TEST,
            SUREFIRE,
        ];
        #[cfg(test)]
        let natives = [
            super::command::LIBTEST,
            super::lines::LINES,
            VITEST,
            JEST,
            MOCHA,
            NODE_TEST,
            TEST_BINARY,
            CTEST,
            PYTHON_TESTS,
            DOTNET_TEST,
            GO_TEST,
            GRADLE_TEST,
            SUREFIRE,
        ];
        natives.into_iter().map(Arc::new).collect()
    });
    &NATIVES
}

/// The runners supplied at run time, in the order they came.
static SUPPLIED: RwLock<Vec<Arc<Runner>>> = RwLock::new(Vec::new());

/// Adds a runner supplied at run time ([`Runner::external`]), in place of
/// one of the same name. Its name is `<pack-id>:<name>`: one without a
/// `:` is refused, so that no native name can be taken.
pub fn register(runner: Runner) -> Result<(), String> {
    let supplied_name = runner
        .id
        .split_once(':')
        .is_some_and(|(pack, own)| !pack.is_empty() && !own.is_empty());
    if !supplied_name {
        return Err(format!(
            "the test runner `{}` is not named `<pack-id>:<name>`",
            runner.id
        ));
    }
    let mut supplied = SUPPLIED.write().unwrap_or_else(|e| e.into_inner());
    supplied.retain(|r| r.id != runner.id);
    supplied.push(Arc::new(runner));
    Ok(())
}

/// Takes away the runner supplied at run time with this name (its pack
/// went). A run of it already started keeps its plan.
pub fn unregister(id: &str) {
    let mut supplied = SUPPLIED.write().unwrap_or_else(|e| e.into_inner());
    supplied.retain(|r| r.id != id);
}

/// Every test runner WEEP knows: the native ones, then those supplied at
/// run time.
pub fn runners() -> Vec<Arc<Runner>> {
    let supplied = SUPPLIED.read().unwrap_or_else(|e| e.into_inner());
    natives().iter().chain(supplied.iter()).cloned().collect()
}

/// The runner with this name, native or supplied at run time.
pub fn runner(id: &str) -> Option<Arc<Runner>> {
    if let Some(native) = natives().iter().find(|r| r.id == id) {
        return Some(native.clone());
    }
    let supplied = SUPPLIED.read().unwrap_or_else(|e| e.into_inner());
    supplied.iter().find(|r| r.id == id).cloned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::{Outcome, Rerun, TestTree};

    /// A runner supplied at run time, as a pack's would be: `ok NAME` and
    /// `not ok NAME` lines of one suite, in words of its own.
    struct Double {
        refuse: bool,
    }

    struct DoubleReader {
        started: bool,
    }

    impl Reader for DoubleReader {
        fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
            let mut out = Vec::new();
            if !self.started {
                self.started = true;
                out.push(TestEvent::Suite {
                    suite: 0,
                    info: Suite {
                        kind: Cow::Owned(format!("{}-kind", "double")),
                        ..Suite::named("checks")
                    },
                });
            }
            let (outcome, name) = match line.strip_prefix("not ok ") {
                Some(name) => (Outcome::Failed, name),
                None => match line.strip_prefix("ok ") {
                    Some(name) => (Outcome::Passed, name),
                    None => {
                        out.push(TestEvent::Text {
                            stream,
                            line: line.into(),
                        });
                        return out;
                    }
                },
            };
            out.push(TestEvent::Finished {
                suite: 0,
                name: name.into(),
                outcome,
                duration: None,
                output: None,
                message: None,
            });
            out
        }
        fn finish(&mut self) -> Vec<TestEvent> {
            Vec::new()
        }
    }

    impl External for Double {
        fn reader(&self) -> Result<Box<dyn Reader>, String> {
            if self.refuse {
                return Err("the pack was started again".into());
            }
            Ok(Box::new(DoubleReader { started: false }))
        }
        fn dialect(&self) -> Dialect {
            Dialect {
                path: Func::Shared(Arc::new(|name: &str| TestPath::split(name, " > "))),
                sides: (Cow::Owned("wanted".into()), Cow::Owned("got".into())),
                bench_unit: Cow::Owned("ops".into()),
                ..Dialect::PLAIN
            }
        }
    }

    fn command() -> Command {
        Command {
            program: "checks".into(),
            args: vec!["--all".into()],
            cwd: PathBuf::from("/w"),
            env: Vec::new(),
            display: "checks --all".into(),
        }
    }

    #[test]
    fn a_runner_supplied_at_run_time_is_found_by_name_and_read() {
        let runner = Runner::external("double:checks", Arc::new(Double { refuse: false }));
        register(runner).unwrap();
        let found = super::runner("double:checks").unwrap();
        assert_eq!(found.id, "double:checks");
        assert!(runners().iter().any(|r| r.id == "double:checks"));
        // Only its own rows go to it, and it has no native extras.
        assert!(found.own_rows_only && (found.is_test)(&command()));
        assert!(!found.reruns_failed && found.variants.is_empty());
        let prepared = (found.setup)(None, None, &command());
        let plan = (found.plan)(&(found.prepare)(&command(), None), &prepared).unwrap();
        assert_eq!(plan.command(), &command());
        assert!(plan.list().is_none() && plan.rerun_failed(&[]).is_none());

        // Its lines become the tree's rows, named in its dialect.
        let mut tree = TestTree::new(plan.dialect());
        assert_eq!(tree.dialect().side_names(), ("wanted", "got"));
        assert_eq!(tree.dialect().bench_unit, "ops");
        tree.begin_run(Rerun::All);
        let mut reader = plan.reader();
        for line in ["building", "ok math > adds", "not ok math > divides"] {
            for event in reader.feed(Stream::Stdout, line) {
                tree.apply(&event);
            }
        }
        for event in reader.finish() {
            tree.apply(&event);
        }
        tree.finish_run(true);
        let counts = tree.counts();
        assert_eq!((counts.passed, counts.failed), (1, 1));
        let failed = tree.failed();
        assert_eq!(failed.len(), 1);
        assert_eq!(failed[0].name, "math > divides");
        assert_eq!(failed[0].suite.kind, "double-kind");

        // Gone with its pack; a native name cannot be taken.
        unregister("double:checks");
        assert!(super::runner("double:checks").is_none());
        let native = Runner::external("libtest", Arc::new(Double { refuse: false }));
        assert!(register(native).is_err());
        assert_eq!(super::runner("libtest").unwrap().id, "libtest");
    }

    #[test]
    fn a_reader_that_cannot_be_made_says_why_and_leaves_the_lines() {
        let runner = Runner::external("double:refuses", Arc::new(Double { refuse: true }));
        let plan = (runner.plan)(&command(), &Prepared::nothing()).unwrap();
        let mut reader = plan.reader();
        let events = reader.feed(Stream::Stdout, "ok a");
        assert!(
            matches!(&events[0], TestEvent::Text { stream: Stream::Stderr, line }
            if line.contains("started again"))
        );
        assert!(matches!(&events[1], TestEvent::Text { line, .. } if line == "ok a"));
        assert_eq!(reader.feed(Stream::Stdout, "ok b").len(), 1);
        assert!(reader.finish().is_empty());
    }
}
