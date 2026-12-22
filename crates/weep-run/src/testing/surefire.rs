//! The Java and Kotlin pack's Maven test runner (rung 3, `docs/java.md`
//! decision 4, "Rung 3: tests"): Maven's Surefire (and Failsafe) behind
//! the seam ([`mod@super::runner`]) as one [`Runner`], `surefire`, the
//! name the language table gives Fleet's `maven` type.
//!
//! - **The commands.** A run of Maven (`mvn`, a project's `mvnw`) through
//!   the `test`, `verify` or `integration-test` phase, or Surefire's or
//!   Failsafe's goal, with no `-DskipTests` ([`is_test`]): Fleet's `maven`
//!   rows once their type is built, a `command` row starting Maven.
//! - **The plan** ([`SurefirePlan`]): the command as it is, but that a run
//!   naming tests (`-Dtest=`) lets a module with none of them pass
//!   (`-Dsurefire.failIfNoSpecifiedTests=false`). Maven gives no event a
//!   test (decision 4): its console says a class runs (`Running
//!   demo.CalcTest`) and its count when it is done (`Tests run: …, Time
//!   elapsed: … -- in demo.CalcTest`), and Surefire writes the class's
//!   JUnit XML then. Nothing is added for the network: a test run is the
//!   user's act (decision 10).
//! - **The reader** ([`SurefireReader`]): a class's suite as its `Running`
//!   line comes; at each count line the module's reports written since the
//!   run started (`target/surefire-reports/TEST-*.xml`, Failsafe's
//!   `failsafe-reports`; the module from Maven's `--- surefire:…:test
//!   (default-test) @ <artifactId> ---` line and the modules' `pom.xml`
//!   files) for the class's tests: outcome, time, output, failure. A
//!   report may hold another class's cases (Surefire 3.2.5 writes a JUnit 5
//!   class's nested classes' and its own into one file): each case goes by
//!   its own `classname`. A build that failed before the tests ran is said.
//! - **Rerun failed and one test**: `-Dtest=<class>#<method>+<method>,…`
//!   (Surefire's own selector; a parameterized test's method whole).
//! - **The gutter**: the tests a Java or Kotlin file's syntax tree shows in
//!   a test source set of a Maven module, as in-memory rows
//!   ([`stand_in`]).

#[cfg(test)]
pub(crate) mod tests;

use super::event::{Outcome, Stream, Suite, Summary, TestEvent};
use super::junit::{self, Displays, Sources};
use super::runner::{
    Dialect, Func, Plan, Prepared, Reader, Runner, SourceFile, SourceTest, TestId,
};
use super::tree::TestTree;
use crate::config::{Command, RunConfig};
use std::borrow::Cow;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, SystemTime};

/// The runner's name in the language table.
pub const ID: &str = "surefire";

/// The name of the row a class that failed outside its tests stands as.
pub use super::gradle::CLASS_FAILED;

/// Maven's options that take the next argument as their value.
const VALUES: [&str; 20] = [
    "-f",
    "--file",
    "-s",
    "--settings",
    "-gs",
    "--global-settings",
    "-t",
    "--toolchains",
    "-pl",
    "--projects",
    "-rf",
    "--resume-from",
    "-P",
    "--activate-profiles",
    "-T",
    "--threads",
    "-l",
    "--log-file",
    "-D",
    "-b",
];

/// The phases and goals that run Surefire's or Failsafe's tests.
fn runs_tests(goal: &str) -> bool {
    matches!(goal, "test" | "verify" | "integration-test")
        || goal.ends_with("surefire:test")
        || goal.ends_with("failsafe:integration-test")
}

/// A Maven command's arguments in parts: its options (each with its
/// value) and its phases and goals.
pub fn parts(args: &[String]) -> (Vec<Vec<String>>, Vec<String>) {
    let mut options = Vec::new();
    let mut goals = Vec::new();
    let mut iter = args.iter();
    while let Some(arg) = iter.next() {
        if arg.starts_with('-') {
            let mut option = vec![arg.clone()];
            if VALUES.contains(&arg.as_str()) {
                option.extend(iter.next().cloned());
            }
            options.push(option);
        } else {
            goals.push(arg.clone());
        }
    }
    (options, goals)
}

/// A `-D` property of the arguments: `-Dname=value` or `-D name=value`.
fn property<'a>(options: &'a [Vec<String>], name: &str) -> Option<&'a str> {
    options.iter().find_map(|o| {
        let text = match o.as_slice() {
            [flag, value] if flag == "-D" => value.as_str(),
            [one] => one.strip_prefix("-D")?,
            _ => return None,
        };
        let (key, value) = text.split_once('=').unwrap_or((text, "true"));
        (key == name).then_some(value)
    })
}

/// [`Runner::is_test`]: Maven through a phase or goal that runs tests,
/// with tests not skipped, not the help or the version.
pub fn is_test(command: &Command) -> bool {
    if !matches!(junit::program_name(&command.program), "mvn" | "mvnw") {
        return false;
    }
    let (options, goals) = parts(&command.args);
    let skipped = property(&options, "skipTests").is_some_and(|v| v != "false")
        || property(&options, "maven.test.skip").is_some_and(|v| v != "false");
    let help = options
        .iter()
        .any(|o| matches!(o[0].as_str(), "-h" | "--help" | "-v" | "--version"));
    !skipped && !help && goals.iter().any(|g| runs_tests(g))
}

/// The arguments of a run WEEP reads: a run naming tests lets a module
/// with none of them pass.
pub fn run_args(args: &[String]) -> Vec<String> {
    let mut out = args.to_vec();
    let (options, _) = parts(args);
    let named = property(&options, "test").is_some() || property(&options, "it.test").is_some();
    if named && property(&options, "surefire.failIfNoSpecifiedTests").is_none() {
        out.push("-Dsurefire.failIfNoSpecifiedTests=false".into());
    }
    out
}

/// A line without its colours (`ESC[…m`) and Maven's level
/// (`[INFO] `, `[ERROR] `, `[WARNING] `).
fn bare(line: &str) -> String {
    let mut out = String::with_capacity(line.len());
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            chars.next();
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
            continue;
        }
        out.push(c);
    }
    for level in ["[INFO] ", "[ERROR] ", "[WARNING] ", "[WARN] ", "[DEBUG] "] {
        if let Some(rest) = out.strip_prefix(level) {
            return rest.to_string();
        }
    }
    out
}

/// A plugin's execution line, `--- surefire:3.2.5:test (default-test) @
/// app ---` (`maven-surefire-plugin:2.22.2:test` before Maven 3.9): the
/// reports' folder name and the module's artifact id.
pub fn execution(line: &str) -> Option<(&'static str, String)> {
    let rest = line.strip_prefix("--- ")?.strip_suffix(" ---")?;
    let (goal, module) = rest.rsplit_once(" @ ")?;
    let plugin = goal.split(':').next()?;
    let reports = if plugin.contains("surefire") {
        "surefire-reports"
    } else if plugin.contains("failsafe") {
        "failsafe-reports"
    } else {
        return None;
    };
    Some((reports, module.trim().to_string()))
}

/// A class's count line: `Tests run: 3, Failures: 1, Errors: 0, Skipped:
/// 0, Time elapsed: 0.04 s <<< FAILURE! -- in demo.CalcTest` (`- in`
/// before Surefire 3.2): the class.
pub fn counted_class(line: &str) -> Option<&str> {
    if !line.starts_with("Tests run: ") {
        return None;
    }
    let (_, class) = line
        .rsplit_once(" -- in ")
        .or_else(|| line.rsplit_once(" - in "))?;
    Some(class.trim())
}

/// The module folders under `dir` by artifact id: each `pom.xml` four
/// levels down, its own `artifactId` (not its parent's).
pub fn modules(dir: &Path) -> HashMap<String, PathBuf> {
    let mut out = HashMap::new();
    walk_poms(dir, 4, &mut out);
    out
}

fn walk_poms(dir: &Path, depth: usize, out: &mut HashMap<String, PathBuf>) {
    if let Ok(text) = std::fs::read_to_string(dir.join("pom.xml")) {
        if let Some(id) = artifact_id(&text) {
            out.entry(id).or_insert_with(|| dir.to_path_buf());
        }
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
                !n.starts_with('.') && !["target", "src", "node_modules"].contains(&n)
            })
        })
        .collect();
    subs.sort();
    for sub in subs {
        walk_poms(&sub, depth - 1, out);
    }
}

/// A `pom.xml`'s own `artifactId`: the first outside its `<parent>`.
pub fn artifact_id(text: &str) -> Option<String> {
    let mut text = text.to_string();
    if let (Some(start), Some(end)) = (text.find("<parent>"), text.find("</parent>")) {
        if start < end {
            text.replace_range(start..end + "</parent>".len(), "");
        }
    }
    let start = text.find("<artifactId>")? + "<artifactId>".len();
    let end = text[start..].find("</artifactId>")? + start;
    Some(text[start..end].trim().to_string())
}

/// One suite of the run: an outermost class of a module.
#[derive(Debug)]
struct ClassSuite {
    module: String,
    info: Suite,
    finished: bool,
    summary: Summary,
}

/// Reads a Maven run: its console's lines, the reports Surefire writes.
#[derive(Debug)]
pub struct SurefireReader {
    cwd: PathBuf,
    /// When the module's tests started (its `T E S T S` banner, less a
    /// second for a file system's coarse times): the reports written
    /// since are this run's; `None` before the banner.
    since: Option<SystemTime>,
    modules: Option<HashMap<String, PathBuf>>,
    /// The module whose tests run, its folder and its reports' folder name.
    current: Option<(String, PathBuf, &'static str)>,
    /// The reports read, as they were then.
    read: HashMap<PathBuf, (SystemTime, u64)>,
    /// The tests said.
    done: HashSet<String>,
    suites: Vec<ClassSuite>,
    sources: Sources,
    /// The test banner came.
    started: bool,
    failed: bool,
}

impl SurefireReader {
    pub fn new(cwd: PathBuf) -> SurefireReader {
        SurefireReader {
            cwd,
            since: None,
            modules: None,
            current: None,
            read: HashMap::new(),
            done: HashSet::new(),
            suites: Vec::new(),
            sources: Sources::default(),
            started: false,
            failed: false,
        }
    }

    fn module_dir(&mut self, id: &str) -> PathBuf {
        let cwd = self.cwd.clone();
        let modules = self.modules.get_or_insert_with(|| modules(&cwd));
        modules.get(id).cloned().unwrap_or(cwd)
    }

    /// The module running, else the folder Maven ran in.
    fn current(&self) -> (String, PathBuf, &'static str) {
        self.current
            .clone()
            .unwrap_or_else(|| (String::new(), self.cwd.clone(), "surefire-reports"))
    }

    fn suite(&mut self, class: &str, out: &mut Vec<TestEvent>) -> usize {
        let (module, dir, _) = self.current();
        let top = junit::top_class(class).to_string();
        let at = match self
            .suites
            .iter()
            .position(|s| s.module == module && s.info.name == top)
        {
            Some(at) => {
                if !self.suites[at].finished {
                    return at;
                }
                at
            }
            None => {
                let info = Suite {
                    above: if module.is_empty() {
                        Vec::new()
                    } else {
                        vec![module.clone()]
                    },
                    name: top.clone(),
                    kind: Cow::Borrowed(""),
                    label: junit::simple_name(&top).to_string(),
                    dir: Some(dir),
                };
                self.suites.push(ClassSuite {
                    module,
                    info,
                    finished: true,
                    summary: Summary::default(),
                });
                self.suites.len() - 1
            }
        };
        self.suites[at].finished = false;
        out.push(TestEvent::Suite {
            suite: at,
            info: self.suites[at].info.clone(),
        });
        out.push(TestEvent::SuiteStarted {
            suite: at,
            test_count: 0,
        });
        at
    }

    fn finish_suite(&mut self, at: usize, out: &mut Vec<TestEvent>) {
        let suite = &mut self.suites[at];
        if !suite.finished {
            suite.finished = true;
            out.push(TestEvent::SuiteFinished {
                suite: at,
                summary: suite.summary.clone(),
                listed: false,
            });
        }
    }

    /// The module's reports written or changed since they were read: each
    /// case not said yet, under its own class's suite.
    fn read_reports(&mut self, out: &mut Vec<TestEvent>) {
        let Some(since) = self.since else {
            return;
        };
        let (_, dir, reports) = self.current();
        let folder = dir.join("target").join(reports);
        for (file, modified) in junit::reports(&folder, since) {
            let len = std::fs::metadata(&file).map(|m| m.len()).unwrap_or(0);
            if self.read.get(&file) == Some(&(modified, len)) {
                continue;
            }
            let Ok(text) = std::fs::read_to_string(&file) else {
                continue;
            };
            self.read.insert(file, (modified, len));
            for case in junit::xml_cases(&text) {
                let full = junit::full_name(&case.class, &case.name);
                if !self.done.insert(full.clone()) {
                    continue;
                }
                let at = self.suite(&case.class, out);
                if let Some(location) = self.sources.place(&dir, &case.class, &case.name) {
                    out.push(TestEvent::Discovered {
                        suite: at,
                        name: full.clone(),
                        ignored: false,
                        message: None,
                        location: Some(location),
                    });
                }
                let outcome = case.outcome();
                let summary = &mut self.suites[at].summary;
                match outcome {
                    Outcome::Passed => summary.passed += 1,
                    Outcome::Failed => summary.failed += 1,
                    Outcome::Ignored => summary.ignored += 1,
                }
                out.push(TestEvent::Finished {
                    suite: at,
                    name: full.clone(),
                    outcome,
                    duration: case.time,
                    output: {
                        let mut text = case.output.clone();
                        if outcome == Outcome::Failed {
                            text.push_str(&junit::failure_text(&case.thrown));
                        }
                        (!text.is_empty()).then_some(text)
                    },
                    message: case.skipped.clone().filter(|m| !m.is_empty()),
                });
                if outcome == Outcome::Failed {
                    if let Some(failure) = junit::failure(&case.thrown, &case.class, Some(&dir)) {
                        out.push(TestEvent::Failure {
                            suite: at,
                            name: full,
                            failure,
                        });
                    }
                }
            }
        }
    }

    fn finish_all(&mut self, out: &mut Vec<TestEvent>) {
        for at in 0..self.suites.len() {
            self.finish_suite(at, out);
        }
    }

    fn on_line(&mut self, line: &str, out: &mut Vec<TestEvent>) {
        if let Some((reports, module)) = execution(line) {
            self.read_reports(out);
            self.finish_all(out);
            let dir = self.module_dir(&module);
            self.current = Some((module, dir, reports));
            self.since = None;
            return;
        }
        if line.trim() == "T E S T S" {
            self.since = Some(SystemTime::now() - Duration::from_secs(1));
            if !std::mem::replace(&mut self.started, true) {
                out.push(TestEvent::BuildFinished { success: true });
            }
            return;
        }
        if let Some(class) = line.strip_prefix("Running ") {
            let class = class.trim();
            if !class.contains(' ') && !class.is_empty() {
                self.suite(class, out);
            }
            return;
        }
        if let Some(class) = counted_class(line) {
            let class = class.to_string();
            self.read_reports(out);
            if junit::top_class(&class) == class {
                let (module, _, _) = self.current();
                if let Some(at) = self
                    .suites
                    .iter()
                    .position(|s| s.module == module && s.info.name == class)
                {
                    self.finish_suite(at, out);
                }
            }
            return;
        }
        if line.starts_with("BUILD FAILURE") {
            self.failed = true;
        }
        if line.starts_with("BUILD ") || line.starts_with("Results:") {
            self.read_reports(out);
            self.finish_all(out);
        }
    }
}

impl Reader for SurefireReader {
    fn feed(&mut self, stream: Stream, text: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        let line = bare(text);
        self.on_line(&line, &mut out);
        out.push(TestEvent::Text {
            stream,
            line: text.to_string(),
        });
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.read_reports(&mut out);
        self.finish_all(&mut out);
        if !self.started {
            // No test ran: the build failed before them (a compiler's
            // error, a dependency not to be had), or there were none.
            out.push(TestEvent::BuildFinished {
                success: !self.failed,
            });
        }
        out
    }
}

/// A Maven test run read through its console and Surefire's reports.
#[derive(Clone, Debug)]
pub struct SurefirePlan {
    source: Command,
    command: Command,
    displays: Displays,
}

impl SurefirePlan {
    pub fn new(source: &Command) -> SurefirePlan {
        let mut command = source.clone();
        command.args = run_args(&source.args);
        junit::redisplay(&mut command);
        SurefirePlan {
            source: source.clone(),
            command,
            displays: Displays::default(),
        }
    }
}

/// The selector of `failed` for `-Dtest=`: each class with its methods
/// (`demo.A#m1+m2`), a class alone where it failed outside its tests,
/// classes joined by `,`.
pub fn test_selector(failed: &[&str]) -> String {
    let mut classes: Vec<(String, Option<Vec<String>>)> = Vec::new();
    for full in failed {
        let (class, name) = junit::split(full);
        let method = (name != CLASS_FAILED && !name.is_empty()).then(|| junit::method(name));
        let entry = match classes.iter_mut().find(|(c, _)| c == class) {
            Some(entry) => entry,
            None => {
                classes.push((class.to_string(), Some(Vec::new())));
                classes.last_mut().expect("pushed")
            }
        };
        match (method, &mut entry.1) {
            (None, methods) => *methods = None,
            (Some(m), Some(methods)) if !methods.iter().any(|x| x == m) => methods.push(m.into()),
            _ => {}
        }
    }
    classes
        .into_iter()
        .map(|(class, methods)| match methods {
            Some(methods) if !methods.is_empty() => format!("{class}#{}", methods.join("+")),
            _ => class,
        })
        .collect::<Vec<_>>()
        .join(",")
}

/// The arguments of a rerun of `failed`: the source's without its
/// `-Dtest`, with `-Dtest=` of the failed tests.
pub fn rerun_args(source: &[String], failed: &[TestId]) -> Option<Vec<String>> {
    if failed.is_empty() {
        return None;
    }
    let names: Vec<&str> = failed.iter().map(|t| t.name.as_str()).collect();
    let mut args: Vec<String> = Vec::new();
    let mut iter = source.iter();
    while let Some(arg) = iter.next() {
        if arg.starts_with("-Dtest=") {
            continue;
        }
        if arg == "-D" {
            match iter.next() {
                Some(value) if value.starts_with("test=") => continue,
                Some(value) => {
                    args.extend([arg.clone(), value.clone()]);
                    continue;
                }
                None => {}
            }
        }
        args.push(arg.clone());
    }
    args.push(format!("-Dtest={}", test_selector(&names)));
    Some(args)
}

impl Plan for SurefirePlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        Box::new(SurefireReader::new(self.source.cwd.clone()))
    }

    fn dialect(&self) -> Dialect {
        super::gradle::dialect(&self.displays)
    }

    fn reruns_failed(&self) -> bool {
        true
    }

    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>> {
        let mut source = self.source.clone();
        source.args = rerun_args(&self.source.args, failed)?;
        junit::redisplay(&mut source);
        Some(Box::new(SurefirePlan::new(&source)))
    }

    fn fallback(&self, _tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        None
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        None
    }

    fn boxed(&self) -> Box<dyn Plan> {
        Box::new(self.clone())
    }
}

/// Whether the build file nearest above `dir` (up to `root`) is Maven's
/// `pom.xml` with no Gradle file beside it: that module's folder.
pub fn maven_module(dir: &Path, root: &Path) -> Option<PathBuf> {
    let mut at = Some(dir);
    while let Some(d) = at {
        if !d.starts_with(root) {
            return None;
        }
        if super::gradle::gradle_project(d, d).is_some() {
            return None;
        }
        if d.join("pom.xml").is_file() {
            return Some(d.to_path_buf());
        }
        at = d.parent();
    }
    None
}

/// [`Runner::claims_source`]: a Java or Kotlin file of a Maven module's
/// test sources inside the workspace, with the module's folder.
fn claims_source(file: &SourceFile) -> Option<PathBuf> {
    let (project, _) = junit::test_source(file.path, file.root)?;
    let module = maven_module(&project, file.root)?;
    (module == project).then_some(project)
}

/// [`Runner::from_source`]: a row for each test or class: Maven's `test`
/// phase with `-Dtest=` of it, from the reactor's top folder when the
/// module is one of several.
fn from_source(_file: &SourceFile, dir: &Path, tests: &[SourceTest]) -> Vec<Option<RunConfig>> {
    let root = _file.root;
    tests
        .iter()
        .map(|test| {
            let titles: Vec<String> = test.titles.iter().map(|t| t.text.clone()).collect();
            let (class, method) = junit::source_class(&titles, test.group)?;
            let selector = match &method {
                Some(method) => format!("{class}#{method}"),
                None => class.clone(),
            };
            let shown = match &method {
                Some(method) => format!("{}.{method}", junit::simple_name(&class)),
                None => junit::simple_name(&class).to_string(),
            };
            stand_in::maven_row(&shown, dir, root, &selector)
        })
        .collect()
}

/// The test rows offered for a workspace's Maven modules: one per module
/// with test sources ("All tests in <artifactId>"), Maven's `test` phase
/// from its reactor's top folder. From the files alone: nothing started.
pub fn offered_test_rows(root: &Path, entries: &[&str], existing: &[RunConfig]) -> Vec<RunConfig> {
    let mut out = Vec::new();
    for (module, _) in super::gradle::test_sets(root, entries, maven_module) {
        let id = std::fs::read_to_string(module.join("pom.xml"))
            .ok()
            .and_then(|t| artifact_id(&t))
            .unwrap_or_else(|| {
                module
                    .file_name()
                    .map(|n| n.to_string_lossy().into_owned())
                    .unwrap_or_default()
            });
        let Some(row) = stand_in::module_row(&format!("All tests in {id}"), &module, root) else {
            continue;
        };
        if !super::gradle::offered_already(existing, &row)
            && !super::gradle::offered_already(&out, &row)
        {
            out.push(row);
        }
    }
    out
}

/// The rows this runner makes until Fleet's `maven` type is built (rung
/// 2's lane B, `crate::jvm`): `command` rows that start Maven as the type
/// will. At the join, [`maven_row`] gives way to the type's own row
/// builder (a `maven` row with `tasks` and `args`).
pub mod stand_in {
    use crate::config::RunConfig;
    use std::path::{Path, PathBuf};

    /// The top folder of the reactor `module` is in: the highest folder
    /// above it (up to `root`) whose `pom.xml` there is, unbroken.
    pub fn reactor_top(module: &Path, root: &Path) -> PathBuf {
        let mut top = module.to_path_buf();
        let mut at = module.parent();
        while let Some(d) = at {
            if !d.starts_with(root) || !d.join("pom.xml").is_file() {
                break;
            }
            top = d.to_path_buf();
            at = d.parent();
        }
        top
    }

    /// The Maven a project runs with: its wrapper (`mvnw` in `dir`) when
    /// the wrapper's distribution is already downloaded (in
    /// `~/.m2/wrapper/dists`), else `mvn` on `PATH`.
    pub fn program(dir: &Path) -> String {
        let name = if cfg!(windows) { "mvnw.cmd" } else { "mvnw" };
        let wrapper = dir.join(name);
        let ready = std::fs::read_to_string(dir.join(".mvn/wrapper/maven-wrapper.properties"))
            .ok()
            .and_then(|text| {
                let url = text.lines().find_map(|l| {
                    l.trim().strip_prefix("distributionUrl").map(|r| {
                        r.trim_start()
                            .trim_start_matches(['=', ':'])
                            .trim()
                            .to_string()
                    })
                })?;
                let file = url.rsplit('/').next()?.to_string();
                let name = file.strip_suffix(".zip").unwrap_or(&file).to_string();
                let home = std::env::var_os(if cfg!(windows) { "USERPROFILE" } else { "HOME" })?;
                let dists = PathBuf::from(home).join(".m2/wrapper/dists").join(name);
                Some(std::fs::read_dir(dists).is_ok_and(|mut e| e.next().is_some()))
            })
            .unwrap_or(false);
        if wrapper.is_file() && ready {
            wrapper.display().to_string()
        } else {
            "mvn".into()
        }
    }

    /// The arguments that run `phase` for the module in `dir` from `top`:
    /// `-pl <module> -am` when it is one of several.
    fn in_reactor(phase: &str, dir: &Path, top: &Path) -> Vec<String> {
        let mut args = vec![phase.to_string()];
        if top != dir {
            let relative = dir.strip_prefix(top).unwrap_or(dir);
            args.extend([
                "-pl".to_string(),
                relative.display().to_string(),
                "-am".to_string(),
            ]);
        }
        args
    }

    /// A row that runs the `test` phase for the module in `dir`, all its
    /// tests.
    pub fn module_row(shown: &str, dir: &Path, root: &Path) -> Option<RunConfig> {
        let top = reactor_top(dir, root);
        // The modules it needs are built with it (`-am`), their tests run
        // too: Maven has no way to build a module's needs without them
        // short of installing them.
        let args = in_reactor("test", dir, &top);
        let row = serde_json::json!({
            "type": "command",
            "name": shown,
            "program": program(&top),
            "args": args,
            "workingDir": top.display().to_string(),
        });
        serde_json::from_value(row).ok()
    }

    /// A row that runs the `test` phase with `-Dtest=<selector>` for the
    /// module in `dir`: in its reactor's top folder with `-pl <module>
    /// -am` when it is one of several.
    pub fn maven_row(shown: &str, dir: &Path, root: &Path, selector: &str) -> Option<RunConfig> {
        let top = reactor_top(dir, root);
        let mut args = in_reactor("test", dir, &top);
        args.push(format!("-Dtest={selector}"));
        args.push("-Dsurefire.failIfNoSpecifiedTests=false".into());
        let row = serde_json::json!({
            "type": "command",
            "name": shown,
            "program": program(&top),
            "args": args,
            "workingDir": top.display().to_string(),
        });
        serde_json::from_value(row).ok()
    }
}

/// Maven's Surefire, on `maven` rows and any command that runs Maven's
/// tests.
pub const SUREFIRE: Runner = Runner {
    id: Cow::Borrowed(ID),
    is_test,
    own_rows_only: false,
    variants: &[],
    prepare: |command, _| command.clone(),
    setup: |_, _, _| Prepared::nothing(),
    reruns_failed: true,
    plan: Func::Static(&|command: &Command, _: &Prepared| {
        if !is_test(command) {
            return None;
        }
        Some(Box::new(SurefirePlan::new(command)) as Box<dyn Plan>)
    }),
    // Rung 4's (`docs/java.md`, lane D): a test under the debugger.
    debug_one: |_, _| None,
    claims_source,
    from_source,
};
