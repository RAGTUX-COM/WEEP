//! The Java and Kotlin pack's Gradle test runner (rung 3, `docs/java.md`
//! decision 4, "Rung 3: tests"): Gradle's own test tasks, read live
//! through an init script of WEEP's, behind the seam
//! ([`mod@super::runner`]) as one [`Runner`], `gradle-test`, the name the
//! language table gives Fleet's `gradle` type.
//!
//! - **The commands.** A run of Gradle (`gradle`, a project's `gradlew`)
//!   with a test task among its tasks (`test`, `:app:test`,
//!   `integrationTest`; [`is_test_task`]) is followed by the Tests tool
//!   ([`is_test`]): Fleet's `gradle` rows once their type is built, a
//!   `command` row starting Gradle. A dry run, the help or a listing of
//!   tasks stays in a run tab.
//! - **The plan** ([`GradlePlan`]): the command with WEEP's init script
//!   (`--init-script`, the file [`INIT_SCRIPT`] written into WEEP's cache
//!   folder, never into the project), `--console=plain` and `--continue`
//!   (a project's failed tests do not stop another's). The script adds a
//!   test listener to every `Test` task that prints each event as a line
//!   `##weep-test {json}` (a class started, a test started and ended with
//!   its result, time, output and failures, Gradle's own failure details
//!   with the framework's two sides), makes the tasks run each time (no
//!   up-to-date or cached result) and lets a filter match nothing in a
//!   project (`failOnNoMatchingTests`). Nothing else of the build
//!   changes, and nothing is added for the network: a test run is the
//!   user's act (decision 10).
//! - **The reader** ([`GradleReader`]): each test task's outermost classes
//!   as suites under the task (`:app:test`), a nested class a group, a
//!   parameterized test's invocations under their method, display names
//!   as the rows' words ([`super::junit`]); a test's place from its class's
//!   source, a failure's from its stack trace. A run whose script gave no
//!   event (a build that cannot take it) is read from Gradle's own JUnit
//!   XML, `build/test-results/<task>/TEST-*.xml`, at its end.
//! - **Rerun failed and one test**: `--tests <class>.<method>` for each
//!   (a nested class by its binary name, `demo.A$B.m`; a parameterized
//!   test's method whole), the failed tests' tasks in place of the run's.
//! - **The gutter**: the tests a Java or Kotlin file's syntax tree shows
//!   (`weep-syntax`'s `jvm_tests`) in a test source set of a Gradle
//!   project, as in-memory rows ([`stand_in`]).

#[cfg(test)]
pub(crate) mod tests;

use super::event::{Outcome, Stream, Suite, Summary, TestEvent};
use super::failure::Failure;
use super::junit::{self, Displays, Sources, Thrown};
use super::runner::{
    Dialect, Func, Plan, Prepared, Reader, Runner, SourceFile, SourceTest, TestId, TestPath,
};
use super::tree::TestTree;
use crate::config::{Command, RunConfig};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::{Duration, SystemTime};

/// The runner's name in the language table.
pub const ID: &str = "gradle-test";

/// WEEP's init script: a test listener printing a line an event.
pub const INIT_SCRIPT: &str = include_str!("gradle/weep-tests.gradle");

/// The script's file name in WEEP's cache folder.
const SCRIPT_NAME: &str = "weep-gradle-tests.gradle";

/// What the script's lines start with.
pub const PREFIX: &str = "##weep-test ";

/// The name of the row a class that failed outside its tests stands as
/// (a `@BeforeAll`, a class that cannot be made).
pub const CLASS_FAILED: &str = "(class failed)";

/// Gradle's options that take the next argument as their value.
const VALUES: [&str; 29] = [
    "--tests",
    "--task",
    "-x",
    "--exclude-task",
    "-I",
    "--init-script",
    "-p",
    "--project-dir",
    "-b",
    "--build-file",
    "-c",
    "--settings-file",
    "--console",
    "--warning-mode",
    "--max-workers",
    "-g",
    "--gradle-user-home",
    "--include-build",
    "--priority",
    "--project-cache-dir",
    "-D",
    "-P",
    "-M",
    "--write-verification-metadata",
    "-F",
    "--dependency-verification",
    "--configuration-cache-problems",
    "--update-locks",
    "--logging",
];

/// Arguments that make a run no test run the tool follows.
const NOT_FOLLOWED: [&str; 10] = [
    "--dry-run",
    "-m",
    "--help",
    "-h",
    "-?",
    "--version",
    "-v",
    "--stop",
    "--status",
    "tasks",
];

/// A Gradle command's arguments in parts: its options (each with its
/// value) and its tasks, in order.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub options: Vec<Vec<String>>,
    pub tasks: Vec<String>,
}

/// [`Parts`] of Gradle's arguments.
pub fn parts(args: &[String]) -> Parts {
    let mut out = Parts::default();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg.starts_with('-') {
            let mut option = vec![arg.clone()];
            if VALUES.contains(&arg.as_str()) {
                option.extend(iter.next().cloned());
            }
            out.options.push(option);
        } else {
            out.tasks.push(arg.clone());
        }
    }
    out
}

/// Whether a task (or task path) names a test task: `test`, `:app:test`,
/// `integrationTest`; not `cleanTest`, `compileTestJava`,
/// `jacocoTestReport`.
pub fn is_test_task(task: &str) -> bool {
    let name = task.rsplit(':').next().unwrap_or(task);
    name == "test"
        || (name.ends_with("Test")
            && !["clean", "compile", "process", "jacoco"]
                .iter()
                .any(|p| name.starts_with(p)))
}

/// [`Runner::is_test`]: Gradle with a test task, not a dry run, help or a
/// listing.
pub fn is_test(command: &Command) -> bool {
    matches!(junit::program_name(&command.program), "gradle" | "gradlew")
        && !command
            .args
            .iter()
            .any(|a| NOT_FOLLOWED.contains(&a.as_str()))
        && parts(&command.args).tasks.iter().any(|t| is_test_task(t))
}

/// The arguments of a run WEEP reads: WEEP's init script, plain console,
/// `--continue`, each unless there.
pub fn run_args(args: &[String], script: Option<&Path>) -> Vec<String> {
    let mut out = args.to_vec();
    if let Some(script) = script {
        let script = script.display().to_string();
        if !args.contains(&script) {
            out.extend(["--init-script".to_string(), script]);
        }
    }
    if !args
        .iter()
        .any(|a| a == "--console" || a.starts_with("--console="))
    {
        out.push("--console=plain".into());
    }
    if !args.iter().any(|a| a == "--continue") {
        out.push("--continue".into());
    }
    out
}

/// What the machine offers this runner's runs ([`Runner::setup`]): WEEP's
/// init script, written into WEEP's cache folder (`None`: it could not
/// be, and runs are read from Gradle's XML).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    pub script: Option<PathBuf>,
}

/// Writes the init script into `dir` (when it is not already there as it
/// is) and gives its path.
pub fn write_script(dir: &Path) -> Option<PathBuf> {
    std::fs::create_dir_all(dir).ok()?;
    let path = dir.join(SCRIPT_NAME);
    let same = std::fs::read_to_string(&path).is_ok_and(|text| text == INIT_SCRIPT);
    if !same {
        // Written whole beside it, then moved: a run started meanwhile
        // never reads half of it.
        let part = dir.join(format!("{SCRIPT_NAME}.{}", std::process::id()));
        std::fs::write(&part, INIT_SCRIPT).ok()?;
        std::fs::rename(&part, &path).ok()?;
    }
    Some(path)
}

fn setup(cache: Option<&Path>) -> Setup {
    let dir = cache
        .map(|c| c.join("test-reports"))
        .unwrap_or_else(std::env::temp_dir);
    Setup {
        script: write_script(&dir),
    }
}

/// One line of the script's, its fields.
#[derive(Debug, Default)]
struct Line {
    event: String,
    task: String,
    dir: Option<String>,
    name: String,
    class: Option<String>,
    display: Option<String>,
    result: Option<String>,
    ms: Option<u64>,
    failures: Vec<Thrown>,
    err: bool,
    text: Option<String>,
}

fn line(text: &str) -> Option<Line> {
    let json = text.strip_prefix(PREFIX)?;
    let value: Value = serde_json::from_str(json).ok()?;
    let field = |k: &str| value.get(k).and_then(Value::as_str).map(str::to_string);
    let failures = value
        .get("failures")
        .and_then(Value::as_array)
        .map(|list| {
            list.iter()
                .map(|f| {
                    let s = |k: &str| f.get(k).and_then(Value::as_str).map(str::to_string);
                    Thrown {
                        message: s("message").unwrap_or_default(),
                        kind: s("type").unwrap_or_default(),
                        stack: s("stack").unwrap_or_default(),
                        expected: s("expected"),
                        actual: s("actual"),
                    }
                })
                .collect()
        })
        .unwrap_or_default();
    Some(Line {
        event: field("e")?,
        task: field("task").unwrap_or_default(),
        dir: field("dir"),
        name: field("name").unwrap_or_default(),
        class: field("cls"),
        display: field("display"),
        result: field("result"),
        ms: value.get("ms").and_then(Value::as_u64),
        failures,
        err: value.get("err").and_then(Value::as_bool).unwrap_or(false),
        text: field("text"),
    })
}

/// One suite of the run: an outermost class of a test task.
#[derive(Debug)]
struct ClassSuite {
    task: String,
    info: Suite,
    said: bool,
    finished: bool,
    summary: Summary,
}

/// Reads a Gradle test run: the init script's lines, else Gradle's XML.
#[derive(Debug)]
pub struct GradleReader {
    /// The folder Gradle ran in.
    cwd: PathBuf,
    /// When the run started: the XML written since is the run's.
    since: SystemTime,
    displays: Displays,
    sources: Sources,
    /// Each test task's project folder.
    tasks: HashMap<String, PathBuf>,
    suites: Vec<ClassSuite>,
    /// Tests seen, for their place said once.
    seen: HashSet<String>,
    /// A line of the script came.
    started: bool,
    /// Gradle said the build failed.
    failed: bool,
}

impl GradleReader {
    pub fn new(cwd: PathBuf, displays: Displays) -> GradleReader {
        GradleReader {
            cwd,
            since: SystemTime::now() - Duration::from_secs(1),
            displays,
            sources: Sources::default(),
            tasks: HashMap::new(),
            suites: Vec::new(),
            seen: HashSet::new(),
            started: false,
            failed: false,
        }
    }

    fn dir_of(&self, task: &str) -> Option<PathBuf> {
        self.tasks.get(task).cloned()
    }

    /// The suite of `class`'s outermost class in `task`, said to the tree
    /// first when it was not.
    fn suite(&mut self, task: &str, class: &str, out: &mut Vec<TestEvent>) -> usize {
        let top = junit::top_class(class).to_string();
        let at = match self
            .suites
            .iter()
            .position(|s| s.task == task && s.info.name == top)
        {
            Some(at) => at,
            None => {
                let info = Suite {
                    above: vec![task.to_string()],
                    name: top.clone(),
                    kind: Cow::Borrowed(""),
                    label: junit::simple_name(&top).to_string(),
                    dir: self.dir_of(task),
                };
                self.suites.push(ClassSuite {
                    task: task.to_string(),
                    info,
                    said: false,
                    finished: false,
                    summary: Summary::default(),
                });
                self.suites.len() - 1
            }
        };
        let suite = &mut self.suites[at];
        if !suite.said || suite.finished {
            suite.said = true;
            suite.finished = false;
            out.push(TestEvent::Suite {
                suite: at,
                info: suite.info.clone(),
            });
            out.push(TestEvent::SuiteStarted {
                suite: at,
                test_count: 0,
            });
        }
        at
    }

    fn finish_suite(&mut self, at: usize, out: &mut Vec<TestEvent>) {
        let suite = &mut self.suites[at];
        if suite.said && !suite.finished {
            suite.finished = true;
            out.push(TestEvent::SuiteFinished {
                suite: at,
                summary: suite.summary.clone(),
                listed: false,
            });
        }
    }

    /// A test's result, with its failure: what the script's `end` and the
    /// XML's case both give.
    #[allow(clippy::too_many_arguments)]
    fn result(
        &mut self,
        at: usize,
        class: &str,
        full: &str,
        outcome: Outcome,
        duration: Option<Duration>,
        output: Option<String>,
        message: Option<String>,
        thrown: &[Thrown],
        out: &mut Vec<TestEvent>,
    ) {
        let summary = &mut self.suites[at].summary;
        match outcome {
            Outcome::Passed => summary.passed += 1,
            Outcome::Failed => summary.failed += 1,
            Outcome::Ignored => summary.ignored += 1,
        }
        // The failure's trace is the pane's text, after what the test
        // printed.
        let output = match (outcome, output) {
            (Outcome::Failed, output) if !thrown.is_empty() => {
                let trace = junit::failure_text(thrown);
                match output {
                    Some(text) => Some(format!("{text}{trace}")),
                    None => {
                        out.push(TestEvent::Output {
                            suite: at,
                            name: full.to_string(),
                            text: trace,
                        });
                        None
                    }
                }
            }
            (_, output) => output,
        };
        out.push(TestEvent::Finished {
            suite: at,
            name: full.to_string(),
            outcome,
            duration,
            output,
            message,
        });
        if outcome == Outcome::Failed {
            let dir = self.suites[at].info.dir.clone();
            if let Some(failure) = junit::failure(thrown, class, dir.as_deref()) {
                out.push(TestEvent::Failure {
                    suite: at,
                    name: full.to_string(),
                    failure,
                });
            }
        }
    }

    /// A test's place, said once before it starts.
    fn discovered(&mut self, at: usize, class: &str, name: &str, full: &str) -> Option<TestEvent> {
        if !self.seen.insert(full.to_string()) {
            return None;
        }
        let dir = self.suites[at].info.dir.clone()?;
        let location = self.sources.place(&dir, class, name)?;
        Some(TestEvent::Discovered {
            suite: at,
            name: full.to_string(),
            ignored: false,
            message: None,
            location: Some(location),
        })
    }

    fn on_line(&mut self, l: Line, out: &mut Vec<TestEvent>) {
        if !std::mem::replace(&mut self.started, true) {
            out.push(TestEvent::BuildFinished { success: true });
        }
        match l.event.as_str() {
            "task" => {
                if let Some(dir) = &l.dir {
                    self.tasks.insert(l.task.clone(), PathBuf::from(dir));
                }
            }
            "suite" => {
                let Some(class) = l.class else { return };
                let at = self.suite(&l.task, &class, out);
                // An outermost class's own words (`@DisplayName`); TestNG
                // gives its full name. A parameterized test's method is a
                // suite of its class too, by its own name.
                if class == self.suites[at].info.name && l.name == class {
                    let label = l
                        .display
                        .filter(|d| !d.is_empty() && *d != class)
                        .unwrap_or_else(|| junit::simple_name(&class).to_string());
                    if label != self.suites[at].info.label {
                        self.suites[at].info.label = label;
                        out.push(TestEvent::Suite {
                            suite: at,
                            info: self.suites[at].info.clone(),
                        });
                    }
                }
            }
            "start" => {
                let Some(class) = l.class else { return };
                let at = self.suite(&l.task, &class, out);
                let full = junit::full_name(&class, &l.name);
                if let Some(display) = &l.display {
                    self.displays.learn(&full, display);
                }
                out.extend(self.discovered(at, &class, &l.name, &full));
                out.push(TestEvent::Started {
                    suite: at,
                    name: full,
                });
            }
            "out" => {
                let text = l.text.unwrap_or_default();
                let stream = if l.err {
                    Stream::Stderr
                } else {
                    Stream::Stdout
                };
                match l.class {
                    // A test's own output.
                    Some(class) if l.name != class => {
                        let at = self.suite(&l.task, &class, out);
                        out.push(TestEvent::Output {
                            suite: at,
                            name: junit::full_name(&class, &l.name),
                            text,
                        });
                    }
                    // A class's or the test JVM's: the console's.
                    _ => out.push(TestEvent::Text {
                        stream,
                        line: text.trim_end_matches('\n').to_string(),
                    }),
                }
            }
            "end" => {
                let Some(class) = l.class else { return };
                let at = self.suite(&l.task, &class, out);
                let full = junit::full_name(&class, &l.name);
                let outcome = match l.result.as_deref() {
                    Some("SUCCESS") => Outcome::Passed,
                    Some("SKIPPED") => Outcome::Ignored,
                    _ => Outcome::Failed,
                };
                let duration = l.ms.map(Duration::from_millis);
                self.result(
                    at,
                    &class,
                    &full,
                    outcome,
                    duration,
                    None,
                    None,
                    &l.failures,
                    out,
                );
            }
            "suite-end" => {
                let Some(class) = l.class else { return };
                let at = self.suite(&l.task, &class, out);
                // A class that failed outside its tests: a row of its own.
                if !l.failures.is_empty() {
                    let full = junit::full_name(&class, CLASS_FAILED);
                    out.push(TestEvent::Started {
                        suite: at,
                        name: full.clone(),
                    });
                    self.result(
                        at,
                        &class,
                        &full,
                        Outcome::Failed,
                        None,
                        None,
                        None,
                        &l.failures,
                        out,
                    );
                }
                if class == self.suites[at].info.name {
                    self.finish_suite(at, out);
                }
            }
            "task-end" => {
                for at in 0..self.suites.len() {
                    if self.suites[at].task == l.task {
                        self.finish_suite(at, out);
                    }
                }
            }
            // The coverage run's own (`jacoco`), and any later kind.
            _ => {}
        }
    }

    /// The run's results from Gradle's JUnit XML, for a run whose script
    /// said nothing: every `build/test-results/<task>/` below the folder
    /// Gradle ran in (four levels), written since the run started.
    fn read_xml(&mut self, out: &mut Vec<TestEvent>) {
        let mut found = Vec::new();
        results_dirs(&self.cwd, 4, &mut found);
        for (project, task_dir) in found {
            let task_name = task_dir
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("test")
                .to_string();
            let task = task_path(&self.cwd, &project, &task_name);
            self.tasks.insert(task.clone(), project.clone());
            for (file, _) in junit::reports(&task_dir, self.since) {
                let Ok(text) = std::fs::read_to_string(&file) else {
                    continue;
                };
                for case in junit::xml_cases(&text) {
                    if !std::mem::replace(&mut self.started, true) {
                        out.push(TestEvent::BuildFinished { success: true });
                    }
                    let at = self.suite(&task, &case.class, out);
                    let full = junit::full_name(&case.class, &case.name);
                    out.extend(self.discovered(at, &case.class, &case.name, &full));
                    let output = (!case.output.is_empty()).then(|| case.output.clone());
                    self.result(
                        at,
                        &case.class,
                        &full,
                        case.outcome(),
                        case.time,
                        output,
                        case.skipped.clone().filter(|m| !m.is_empty()),
                        &case.thrown,
                        out,
                    );
                }
            }
        }
    }
}

/// The test task path of `task` in `project` as Gradle run in `cwd`
/// names it: `:test` at the folder, `:app:test` in its `app`.
fn task_path(cwd: &Path, project: &Path, task: &str) -> String {
    let relative = project.strip_prefix(cwd).unwrap_or(project);
    let mut path = String::new();
    for part in relative.components() {
        path.push(':');
        path.push_str(&part.as_os_str().to_string_lossy());
    }
    format!("{path}:{task}")
}

/// Each `build/test-results/<task>/` below `dir`, with its project's
/// folder, `depth` levels down; hidden folders and outputs passed over.
fn results_dirs(dir: &Path, depth: usize, out: &mut Vec<(PathBuf, PathBuf)>) {
    if let Ok(tasks) = std::fs::read_dir(dir.join("build").join("test-results")) {
        let mut tasks: Vec<PathBuf> = tasks
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.is_dir())
            .collect();
        tasks.sort();
        out.extend(tasks.into_iter().map(|t| (dir.to_path_buf(), t)));
    }
    if depth == 0 {
        return;
    }
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    let mut subs: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .filter(|e| e.file_type().is_ok_and(|t| t.is_dir()))
        .map(|e| e.path())
        .filter(|p| {
            p.file_name().and_then(|n| n.to_str()).is_some_and(|n| {
                !n.starts_with('.') && !["build", "src", "node_modules", "target"].contains(&n)
            })
        })
        .collect();
    subs.sort();
    for sub in subs {
        results_dirs(&sub, depth - 1, out);
    }
}

impl Reader for GradleReader {
    fn feed(&mut self, stream: Stream, text: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        if let Some(l) = line(text) {
            self.on_line(l, &mut out);
            return out;
        }
        let t = text.trim();
        if t.starts_with("BUILD FAILED") || t.starts_with("FAILURE: Build failed") {
            self.failed = true;
        }
        out.push(TestEvent::Text {
            stream,
            line: text.to_string(),
        });
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        if !self.started {
            self.read_xml(&mut out);
        }
        if !self.started {
            // No test ran: Gradle refused, or the build failed before
            // them (a compiler's error), or there were none.
            out.push(TestEvent::BuildFinished {
                success: !self.failed,
            });
        }
        for at in 0..self.suites.len() {
            self.finish_suite(at, &mut out);
        }
        out
    }
}

/// A Gradle test run read through WEEP's init script.
#[derive(Clone, Debug)]
pub struct GradlePlan {
    source: Command,
    command: Command,
    script: Option<PathBuf>,
    displays: Displays,
}

impl GradlePlan {
    pub fn new(source: &Command, script: Option<&Path>) -> GradlePlan {
        GradlePlan::with_displays(source, script, Displays::default())
    }

    fn with_displays(source: &Command, script: Option<&Path>, displays: Displays) -> GradlePlan {
        let mut command = source.clone();
        command.args = run_args(&source.args, script);
        junit::redisplay(&mut command);
        GradlePlan {
            source: source.clone(),
            command,
            script: script.map(Path::to_path_buf),
            displays,
        }
    }
}

/// A test's filter for `--tests`: `<class>.<method>`, a class's alone for
/// its failure outside its tests.
pub fn test_filter(full: &str) -> String {
    let (class, name) = junit::split(full);
    if name == CLASS_FAILED || name.is_empty() {
        return class.to_string();
    }
    format!("{class}.{}", junit::method(name))
}

/// The arguments of a rerun of `failed`: the source's options without
/// its `--tests`, the failed tests' tasks (the source's test tasks where
/// a test names none), `--tests` of each.
pub fn rerun_args(source: &[String], failed: &[TestId]) -> Option<Vec<String>> {
    if failed.is_empty() {
        return None;
    }
    let parts = parts(source);
    let mut tasks: Vec<String> = Vec::new();
    for test in failed {
        match test.suite.above.first() {
            Some(task) if !tasks.contains(task) => tasks.push(task.clone()),
            Some(_) => {}
            None => {
                for task in parts.tasks.iter().filter(|t| is_test_task(t)) {
                    if !tasks.contains(task) {
                        tasks.push(task.clone());
                    }
                }
            }
        }
    }
    let mut args = tasks;
    for option in &parts.options {
        if option[0] != "--tests" && !option[0].starts_with("--tests=") {
            args.extend(option.iter().cloned());
        }
    }
    let mut filters: Vec<String> = Vec::new();
    for test in failed {
        let filter = test_filter(&test.name);
        if !filters.contains(&filter) {
            filters.push(filter);
        }
    }
    for filter in filters {
        args.extend(["--tests".to_string(), filter]);
    }
    Some(args)
}

fn no_failure(_: &str, _: Option<&str>) -> Option<Failure> {
    None
}

fn texts_as_given(c: &super::failure::Comparison) -> (String, String) {
    (c.left.clone(), c.right.clone())
}

/// How a JVM run's tests read, its display names from `displays`:
/// failures come with the results; `expected` on the left.
pub fn dialect(displays: &Displays) -> Dialect {
    let displays = displays.clone();
    Dialect {
        path: Func::Shared(Arc::new(move |name: &str| -> TestPath {
            displays.path(name)
        })),
        failure: Func::Static(&no_failure),
        texts: Func::Static(&texts_as_given),
        sides: (Cow::Borrowed("expected"), Cow::Borrowed("actual")),
        bench_unit: Cow::Borrowed(""),
    }
}

impl Plan for GradlePlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        Box::new(GradleReader::new(
            self.source.cwd.clone(),
            self.displays.clone(),
        ))
    }

    fn dialect(&self) -> Dialect {
        dialect(&self.displays)
    }

    fn reruns_failed(&self) -> bool {
        true
    }

    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>> {
        let mut source = self.source.clone();
        source.args = rerun_args(&self.source.args, failed)?;
        junit::redisplay(&mut source);
        Some(Box::new(GradlePlan::with_displays(
            &source,
            self.script.as_deref(),
            self.displays.clone(),
        )))
    }

    fn fallback(&self, _tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        // The XML is read by the same run's reader.
        None
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        // Gradle has no listing of a test task's tests; their places come
        // from the sources at the first run.
        None
    }

    fn boxed(&self) -> Box<dyn Plan> {
        Box::new(self.clone())
    }
}

/// Whether the build file nearest above `dir` (up to `root`) is Gradle's:
/// the project folder that holds it, else `None` (Maven's `pom.xml`
/// alone, or nothing).
pub fn gradle_project(dir: &Path, root: &Path) -> Option<PathBuf> {
    let mut at = Some(dir);
    while let Some(d) = at {
        if !d.starts_with(root) {
            return None;
        }
        let gradle = [
            "build.gradle",
            "build.gradle.kts",
            "settings.gradle",
            "settings.gradle.kts",
        ]
        .iter()
        .any(|f| d.join(f).is_file());
        if gradle {
            return Some(d.to_path_buf());
        }
        if d.join("pom.xml").is_file() {
            return None;
        }
        at = d.parent();
    }
    None
}

/// [`Runner::claims_source`]: a Java or Kotlin file of a Gradle project's
/// test source set (`src/test/java`, `src/integrationTest/kotlin`) inside
/// the workspace, with the project's folder.
fn claims_source(file: &SourceFile) -> Option<PathBuf> {
    let (project, _set) = junit::test_source(file.path, file.root)?;
    let gradle = gradle_project(&project, file.root)?;
    (gradle == project).then_some(project)
}

/// [`Runner::from_source`]: a row for each test or class: the source
/// set's test task (`test`, `integrationTest`) in the project's folder
/// with `--tests` of it.
fn from_source(file: &SourceFile, dir: &Path, tests: &[SourceTest]) -> Vec<Option<RunConfig>> {
    let task = junit::test_source(file.path, file.root)
        .map(|(_, set)| set)
        .unwrap_or_else(|| "test".into());
    tests
        .iter()
        .map(|test| {
            let titles: Vec<String> = test.titles.iter().map(|t| t.text.clone()).collect();
            let (class, method) = junit::source_class(&titles, test.group)?;
            let filter = match &method {
                Some(method) => format!("{class}.{method}"),
                None => class.clone(),
            };
            let shown = match &method {
                Some(method) => format!("{}.{method}", junit::simple_name(&class)),
                None => junit::simple_name(&class).to_string(),
            };
            stand_in::gradle_row(&shown, dir, file.root, &task, &filter)
        })
        .collect()
}

/// The test sets of a workspace's JVM projects whose nearest build file
/// is the build tool's (`owner`: [`gradle_project`] or
/// `surefire::maven_module`): each project's folder with its test sets'
/// names, from the file names alone (`entries`, relative to `root`), in
/// path order.
pub fn test_sets(
    root: &Path,
    entries: &[&str],
    owner: fn(&Path, &Path) -> Option<PathBuf>,
) -> Vec<(PathBuf, Vec<String>)> {
    let mut out: Vec<(PathBuf, Vec<String>)> = Vec::new();
    for entry in entries {
        let path = root.join(entry);
        let java = path.extension().is_some_and(|e| e == "java" || e == "kt");
        let Some((project, set)) = java.then(|| junit::test_source(&path, root)).flatten() else {
            continue;
        };
        if owner(&project, root).as_deref() != Some(project.as_path()) {
            continue;
        }
        match out.iter_mut().find(|(p, _)| *p == project) {
            Some((_, sets)) if !sets.contains(&set) => sets.push(set),
            Some(_) => {}
            None => out.push((project, vec![set])),
        }
    }
    out.sort();
    for (_, sets) in &mut out {
        sets.sort();
    }
    out
}

/// A project's name in an offered row: its folder's.
fn project_name(dir: &Path, root: &Path) -> String {
    dir.file_name()
        .or_else(|| root.file_name())
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_default()
}

/// Whether `existing` has `row` already: by name, or a row of the same
/// program, arguments and folder.
pub fn offered_already(existing: &[RunConfig], row: &RunConfig) -> bool {
    existing.iter().any(|e| {
        e.name == row.name
            || (e.kind == row.kind
                && e.program == row.program
                && e.args == row.args
                && e.working_dir == row.working_dir)
    })
}

/// The test rows offered for a workspace's Gradle projects (IDEA makes a
/// configuration on a click; WEEP offers them beside run.json's, as the
/// Go pack offers a row per module): one per project and test set with
/// sources ("All tests in app", "All tests in app (integrationTest)"),
/// its task in its folder. From the file names alone: nothing started.
/// A row `existing` has already is not offered again; nothing is written
/// until the user edits one.
pub fn offered_test_rows(root: &Path, entries: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let mut out = Vec::new();
    for (project, sets) in test_sets(root, entries, gradle_project) {
        for set in sets {
            let mut name = format!("All tests in {}", project_name(&project, root));
            if set != "test" {
                name.push_str(&format!(" ({set})"));
            }
            let Some(row) = stand_in::task_row(&name, &project, root, &set) else {
                continue;
            };
            if !offered_already(existing, &row) && !offered_already(&out, &row) {
                out.push(row);
            }
        }
    }
    out
}

/// The rows this runner makes until Fleet's `gradle` type is built (rung
/// 2's lane B, `crate::jvm`): `command` rows that start Gradle as the
/// type will. At the join, [`gradle_row`] gives way to the type's own
/// row builder (a `gradle` row with `tasks` and `args`).
pub mod stand_in {
    use crate::config::RunConfig;
    use std::path::{Path, PathBuf};

    /// The Gradle a project runs with: its wrapper (`gradlew` at the
    /// project or a folder above it up to `root`) when the wrapper's
    /// distribution is already downloaded, else `gradle` on `PATH`
    /// (decision 6: a wrapper's download is not WEEP's to start).
    pub fn program(dir: &Path, root: &Path) -> String {
        let name = if cfg!(windows) {
            "gradlew.bat"
        } else {
            "gradlew"
        };
        let mut at = Some(dir);
        while let Some(d) = at {
            if !d.starts_with(root) {
                break;
            }
            let wrapper = d.join(name);
            if wrapper.is_file() && wrapper_ready(d) {
                return wrapper.display().to_string();
            }
            at = d.parent();
        }
        "gradle".into()
    }

    /// Whether a wrapper's distribution (its
    /// `gradle-wrapper.properties`' `distributionUrl`) is in Gradle's user
    /// home (`GRADLE_USER_HOME`, else `~/.gradle`) already.
    pub fn wrapper_ready(dir: &Path) -> bool {
        let home = std::env::var_os("GRADLE_USER_HOME")
            .map(PathBuf::from)
            .or_else(|| {
                std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })
                    .map(|h| PathBuf::from(h).join(".gradle"))
            });
        home.is_some_and(|home| wrapper_ready_in(dir, &home))
    }

    /// [`wrapper_ready`] with Gradle's user home given.
    pub fn wrapper_ready_in(dir: &Path, home: &Path) -> bool {
        let properties = dir.join("gradle/wrapper/gradle-wrapper.properties");
        let Ok(text) = std::fs::read_to_string(properties) else {
            return false;
        };
        let Some(url) = text.lines().find_map(|l| {
            l.trim()
                .strip_prefix("distributionUrl")
                .map(|r| r.trim_start().trim_start_matches(['=', ':']).trim())
        }) else {
            return false;
        };
        let file = url.rsplit('/').next().unwrap_or(url);
        let name = file.strip_suffix(".zip").unwrap_or(file);
        std::fs::read_dir(home.join("wrapper/dists").join(name))
            .is_ok_and(|mut e| e.next().is_some())
    }

    /// A row that runs one test task of the project in `dir`, all its
    /// tests.
    pub fn task_row(shown: &str, dir: &Path, root: &Path, task: &str) -> Option<RunConfig> {
        let row = serde_json::json!({
            "type": "command",
            "name": shown,
            "program": program(dir, root),
            "args": [task],
            "workingDir": dir.display().to_string(),
        });
        serde_json::from_value(row).ok()
    }

    /// A row that runs one test task of the project in `dir` with
    /// `--tests <filter>`.
    pub fn gradle_row(
        shown: &str,
        dir: &Path,
        root: &Path,
        task: &str,
        filter: &str,
    ) -> Option<RunConfig> {
        let row = serde_json::json!({
            "type": "command",
            "name": shown,
            "program": program(dir, root),
            "args": [task, "--tests", filter],
            "workingDir": dir.display().to_string(),
        });
        serde_json::from_value(row).ok()
    }
}

/// Gradle's test tasks, on `gradle` rows and any command that runs one.
pub const GRADLE_TEST: Runner = Runner {
    id: Cow::Borrowed(ID),
    is_test,
    own_rows_only: false,
    variants: &[],
    prepare: |command, _| command.clone(),
    setup: |cache, _, _| Prepared::new(setup(cache)),
    reruns_failed: true,
    plan: Func::Static(&|command: &Command, prepared: &Prepared| {
        if !is_test(command) {
            return None;
        }
        let script = prepared.get::<Setup>().and_then(|s| s.script.clone());
        Some(Box::new(GradlePlan::new(command, script.as_deref())) as Box<dyn Plan>)
    }),
    // Rung 4's (`docs/java.md`, lane D): a test under the debugger.
    debug_one: |_, _| None,
    claims_source,
    from_source,
};
