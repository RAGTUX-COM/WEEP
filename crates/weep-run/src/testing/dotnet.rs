//! The C# and F# pack's test runner (rung 3, `docs/csharp.md` decision 4,
//! option 1): `dotnet test` through VSTest behind the seam
//! ([`mod@super::runner`]) as one [`Runner`], `dotnet-test`, the name the
//! language table gives Fleet's `dotnet-test-experimental` type. xUnit
//! (v2), NUnit and MSTest alike, C# and F# alike: the adapters' own.
//!
//! - **The commands.** A run of `dotnet test` the Tests tool follows
//!   ([`is_test`]): Fleet's `dotnet-test-experimental` rows
//!   (`crate::dotnet::test_line`), a `command` row starting `dotnet test`.
//!   A listing (`--list-tests`), the help, or a run on
//!   Microsoft.Testing.Platform (the folder's `global.json` asks for it, or
//!   the project is one of the platform's, `crate::dotnet::testing_platform`)
//!   goes to a run tab, where the platform's refusal is said in words.
//! - **The plan** ([`DotnetPlan`]): the command with the console logger at
//!   normal verbosity (a line per result as it comes) and the TRX logger
//!   (`LogFilePrefix`, a file per project and framework) into a folder of
//!   WEEP's cache (`--results-directory`, never the project's), NUnit told
//!   to name tests by their full names (`NUnit.DisplayName=FullName`, a
//!   run setting the others ignore), and the CLI's words in English
//!   (`DOTNET_CLI_UI_LANGUAGE`), which the reader reads.
//! - **The reader** ([`DotnetReader`]): the console's lines as the tests
//!   end, the TRX file of each project as its `Results File:` line comes
//!   (and any left at the end) for the tree: each test's outcome, time,
//!   output, message, stack and place, and an equality's two sides
//!   ([`failures`]).
//! - **Rerun failed and one test**: `--filter` with `FullyQualifiedName=`
//!   of each (a theory's or test case's row runs its method's rows).
//! - **The gutter**: the tests a C# or F# file's syntax tree shows
//!   (`weep-syntax`'s `dotnettests`) in a test project, as in-memory
//!   `dotnet-test-experimental` rows.
//!
//! - **Debug a test** (rung 4, netcoredbg): [`Runner::debug_one`] is a
//!   `dotnet-test-experimental` row of the run's project narrowed to the
//!   test's method, which the debugger runs with `VSTEST_HOST_DEBUG` and
//!   attaches to its host (`crate::dotnet::debug`).

pub mod failures;
pub mod trx;

#[cfg(test)]
mod tests;

use super::event::{Outcome, Stream, Suite, Summary, TestEvent};
use super::runner::{
    Dialect, Func, Plan, Prepared, Reader, Runner, SourceFile, SourceTest, TestId, TestPath,
};
use super::tree::TestTree;
use crate::config::{Command, RunConfig};
use crate::dotnet as rows;
use std::borrow::Cow;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The runner's name in the language table.
pub const ID: &str = "dotnet-test";

/// What the machine offers this runner's runs ([`Runner::setup`]): the
/// folder the TRX files go to.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Setup {
    /// `test-reports` in WEEP's cache folder, else the system's temporary
    /// folder.
    pub scratch: PathBuf,
}

const REPORTS_DIR: &str = "test-reports";

fn setup(cache: Option<&Path>) -> Setup {
    let scratch = cache
        .map(|c| c.join(REPORTS_DIR))
        .filter(|dir| std::fs::create_dir_all(dir).is_ok())
        .unwrap_or_else(std::env::temp_dir);
    Setup { scratch }
}

/// A results folder no other run has: the process, a count.
fn results_dir(scratch: &Path) -> PathBuf {
    use std::sync::atomic::{AtomicUsize, Ordering};
    static NEXT: AtomicUsize = AtomicUsize::new(0);
    scratch.join(format!(
        "weep-dotnet-{}-{}",
        std::process::id(),
        NEXT.fetch_add(1, Ordering::Relaxed)
    ))
}

/// A program's own name: no folder, no `.exe`.
fn program_name(program: &str) -> &str {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    name.strip_suffix(".exe").unwrap_or(name)
}

/// Arguments of `dotnet test` that make a run no test run the tool
/// follows.
const NOT_FOLLOWED: [&str; 5] = ["--list-tests", "-t", "-h", "--help", "-?"];

/// `dotnet test`'s options that take the next argument as their value.
const VALUES: [&str; 22] = [
    "--filter",
    "--logger",
    "-l",
    "--results-directory",
    "--settings",
    "-s",
    "--framework",
    "-f",
    "--configuration",
    "-c",
    "--runtime",
    "-r",
    "--arch",
    "-a",
    "--os",
    "--output",
    "-o",
    "--test-adapter-path",
    "--collect",
    "--diag",
    "--verbosity",
    "-v",
];

/// The project, solution or folder a `dotnet test` command tests: its
/// first argument that is no option (nor an option's value), against its
/// folder; the folder itself without one.
pub fn target(command: &Command) -> PathBuf {
    let mut value = false;
    for arg in command.args.iter().skip(1) {
        if arg == "--" {
            break;
        }
        if std::mem::take(&mut value) {
            continue;
        }
        if arg.starts_with('-') {
            value = VALUES.contains(&arg.as_str());
            continue;
        }
        let path = Path::new(arg);
        return if path.is_absolute() {
            path.to_path_buf()
        } else {
            command.cwd.join(path)
        };
    }
    command.cwd.clone()
}

/// Whether `command` is a `dotnet test` run on Microsoft.Testing.Platform:
/// the `global.json` of its folder asks for it, or the project it tests
/// is one of the platform's.
pub fn on_testing_platform(command: &Command) -> bool {
    let target = target(command);
    let dir = if target.is_dir() {
        target.clone()
    } else {
        target.parent().map(Path::to_path_buf).unwrap_or_default()
    };
    if rows::global_json_testing_platform(&dir) {
        return true;
    }
    let project = target
        .extension()
        .and_then(|e| e.to_str())
        .is_some_and(|e| rows::PROJECT_EXTENSIONS.contains(&e));
    project && rows::testing_platform(&target).is_some()
}

/// [`Runner::is_test`]: `dotnet test` on VSTest, not a listing nor help.
pub fn is_test(command: &Command) -> bool {
    program_name(&command.program) == rows::PROGRAM
        && command.args.first().is_some_and(|a| a == "test")
        && !command
            .args
            .iter()
            .take_while(|a| *a != "--")
            .any(|a| NOT_FOLLOWED.contains(&a.as_str()))
        && !on_testing_platform(command)
}

/// `args` without the option `names` and their values (`--x v` and
/// `--x:v` alike), before a `--`.
fn without(args: &[String], names: &[&str]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut skip = false;
    let mut rest = false;
    for arg in args {
        if rest {
            out.push(arg.clone());
            continue;
        }
        if arg == "--" {
            rest = true;
            out.push(arg.clone());
            continue;
        }
        if std::mem::take(&mut skip) {
            continue;
        }
        if names.contains(&arg.as_str()) {
            skip = true;
            continue;
        }
        if names
            .iter()
            .any(|n| arg.starts_with(&format!("{n}:")) || arg.starts_with(&format!("{n}=")))
        {
            continue;
        }
        out.push(arg.clone());
    }
    out
}

/// The user's console loggers taken out (the plan's is the one read),
/// other loggers kept.
fn without_console_logger(args: &[String]) -> Vec<String> {
    let mut out = Vec::with_capacity(args.len());
    let mut iter = args.iter().peekable();
    while let Some(arg) = iter.next() {
        if arg == "--" {
            out.push(arg.clone());
            out.extend(iter.by_ref().cloned());
            break;
        }
        if arg == "--logger" || arg == "-l" {
            if let Some(value) = iter.peek() {
                if value.starts_with("console") {
                    iter.next();
                    continue;
                }
            }
        }
        out.push(arg.clone());
    }
    out
}

/// The run setting that makes NUnit name a test by its full name, as
/// xUnit does: the live lines then name the class.
pub const NUNIT_FULL_NAMES: &str = "NUnit.DisplayName=FullName";

/// The arguments of a run WEEP reads: the user's (their console logger and
/// results folder taken out), the console logger at normal verbosity, the
/// TRX logger into `results`, and NUnit's full names as a run setting
/// after `--`.
pub fn run_args(user: &[String], results: &Path) -> Vec<String> {
    let mut args = without_console_logger(&without(user, &["--results-directory"]));
    let ours = [
        "--logger".to_string(),
        "console;verbosity=normal".to_string(),
        "--logger".to_string(),
        "trx;LogFilePrefix=weep".to_string(),
        "--results-directory".to_string(),
        results.display().to_string(),
    ];
    match args.iter().position(|a| a == "--") {
        Some(at) => {
            args.splice(at..at, ours);
        }
        None => {
            args.extend(ours);
            args.push("--".into());
        }
    }
    if !args.iter().any(|a| a.starts_with("NUnit.DisplayName=")) {
        args.push(NUNIT_FULL_NAMES.into());
    }
    args
}

/// A test's name as VSTest's `FullyQualifiedName` has it: the tree's name
/// without a theory's, test case's or data row's arguments (xUnit's and
/// MSTest's rows share their method's; NUnit's filter takes the method's
/// for all its cases).
pub fn qualified_name(name: &str) -> &str {
    match name.find('(') {
        Some(at) => name[..at].trim_end(),
        None => name,
    }
}

/// The filter that runs exactly the tests `names` (the tree's names).
pub fn filter_of(names: &[&str]) -> String {
    let mut seen: Vec<&str> = Vec::new();
    for name in names {
        let q = qualified_name(name);
        if !seen.contains(&q) {
            seen.push(q);
        }
    }
    seen.iter()
        .map(|q| format!("FullyQualifiedName={}", rows::filter_value(q)))
        .collect::<Vec<_>>()
        .join("|")
}

/// `user` with its filter replaced by `filter`.
pub fn filtered(user: &[String], filter: &str) -> Vec<String> {
    let mut args = without(user, &["--filter"]);
    let at = args.iter().position(|a| a == "--").unwrap_or(args.len());
    args.splice(at..at, ["--filter".to_string(), filter.to_string()]);
    args
}

/// A test's name in parts: `Demo.X.MathTests+Inner.Nested` as the
/// namespace's row, the class's and the nested class's, then the test;
/// a theory's or test case's row (`Even(a: 2, b: 3)`, `Even (2,3)`) under
/// its method's.
pub fn path(name: &str) -> TestPath {
    let head = qualified_name(name);
    let Some((class, method)) = head.rsplit_once('.') else {
        return TestPath::plain(name);
    };
    let mut groups: Vec<String> = Vec::new();
    let types = match class.rsplit_once('.') {
        Some((namespace, types)) => {
            groups.push(namespace.to_string());
            types
        }
        None => class,
    };
    groups.extend(types.split('+').map(str::to_string));
    let leaf = name[class.len() + 1..].to_string();
    if head.len() < name.len() {
        groups.push(method.to_string());
    }
    TestPath {
        groups,
        leaf,
        location: None,
        within: Vec::new(),
    }
}

/// Names split as [`path`] does; failures as the results say them, or
/// the console's block; `expected` on the left.
pub const DIALECT: Dialect = Dialect {
    path: Func::Static(&path),
    failure: Func::Static(&failures::from_output),
    texts: Func::Static(&failures::texts),
    sides: (Cow::Borrowed("expected"), Cow::Borrowed("actual")),
    bench_unit: Cow::Borrowed("ms"),
};

/// Whether a live line's name is a full name the TRX file will give too
/// (`<namespace>.<class>.<method>`, xUnit's and NUnit's with full names):
/// a dotted type name with no space before the method. MSTest's and
/// custom display names wait for the file, which names the class.
pub fn is_full_name(name: &str) -> bool {
    let head = qualified_name(name);
    head.rsplit_once('.').is_some_and(|(class, method)| {
        !class.is_empty()
            && !method.is_empty()
            && class
                .chars()
                .all(|c| c.is_alphanumeric() || matches!(c, '.' | '_' | '+' | '`'))
    })
}

/// A result line of the console logger: `  Passed <name> [6 ms]`.
fn result_line(line: &str) -> Option<(Outcome, String, Option<Duration>)> {
    let rest = line.strip_prefix("  ")?;
    let (outcome, rest) = [
        ("Passed ", Outcome::Passed),
        ("Failed ", Outcome::Failed),
        ("Skipped ", Outcome::Ignored),
    ]
    .iter()
    .find_map(|(word, outcome)| Some((*outcome, rest.strip_prefix(word)?)))?;
    if rest.starts_with(' ') || rest.is_empty() {
        return None;
    }
    let (name, time) = match rest.rsplit_once(" [") {
        Some((name, time)) if time.ends_with(']') => (name, Some(&time[..time.len() - 1])),
        _ => (rest, None),
    };
    Some((outcome, name.to_string(), time.and_then(console_time)))
}

/// The console's time: `6 ms`, `< 1 ms`, `2 s`, `1 m 3 s`, `1 h 2 m`.
fn console_time(text: &str) -> Option<Duration> {
    if text.starts_with('<') {
        return Some(Duration::ZERO);
    }
    let words: Vec<&str> = text.split_whitespace().collect();
    let mut total = 0.0;
    for pair in words.chunks(2) {
        let [number, unit] = pair else { return None };
        let n: f64 = number.parse().ok()?;
        total += n * match *unit {
            "ms" => 0.001,
            "s" => 1.0,
            "m" => 60.0,
            "h" => 3600.0,
            _ => return None,
        };
    }
    Some(Duration::from_secs_f64(total))
}

/// A framework as VSTest names it, `.NETCoreApp,Version=v10.0`, as a
/// project names it, `net10.0` (`.NETFramework,Version=v4.8` as `net48`);
/// any other as it is.
pub fn short_framework(framework: &str) -> String {
    let Some((name, version)) = framework.split_once(",Version=v") else {
        return framework.to_string();
    };
    match name {
        ".NETCoreApp" => format!("net{version}"),
        ".NETFramework" => format!("net{}", version.replace('.', "")),
        ".NETStandard" => format!("netstandard{version}"),
        _ => framework.to_string(),
    }
}

/// One test assembly of the run.
#[derive(Debug)]
struct Assembly {
    path: String,
    /// Its `Results File:` has not come.
    open: bool,
    finished: HashSet<String>,
}

/// Reads a `dotnet test` run: the console logger's lines and the TRX
/// files.
#[derive(Debug)]
pub struct DotnetReader {
    /// Where the TRX files are written: read, then removed.
    results: PathBuf,
    /// The folder the places of a run's tests are read against.
    dir: PathBuf,
    /// What the run tests (for a restore's words).
    target: PathBuf,
    assemblies: Vec<Assembly>,
    read: HashSet<PathBuf>,
    said: bool,
}

impl DotnetReader {
    pub fn new(results: PathBuf, dir: PathBuf, target: PathBuf) -> DotnetReader {
        DotnetReader {
            results,
            dir,
            target,
            assemblies: Vec::new(),
            read: HashSet::new(),
            said: false,
        }
    }

    /// The suite of an assembly, said when it is new.
    fn assembly(&mut self, path: &str, framework: &str, out: &mut Vec<TestEvent>) -> usize {
        if let Some(at) = self.assemblies.iter().position(|a| a.path == path) {
            return at;
        }
        if self.assemblies.is_empty() {
            out.push(TestEvent::BuildFinished { success: true });
        }
        let name = Path::new(path)
            .file_stem()
            .map(|s| s.to_string_lossy().into_owned())
            .unwrap_or_else(|| path.to_string());
        let at = self.assemblies.len();
        self.assemblies.push(Assembly {
            path: path.to_string(),
            open: true,
            finished: HashSet::new(),
        });
        out.push(TestEvent::Suite {
            suite: at,
            info: Suite {
                kind: Cow::Owned(framework.to_string()),
                dir: Some(self.dir.clone()),
                ..Suite::named(&name)
            },
        });
        at
    }

    /// The events of a TRX file, once.
    fn read_trx(&mut self, file: &Path, out: &mut Vec<TestEvent>) {
        if !self.read.insert(file.to_path_buf()) {
            return;
        }
        let Ok(text) = std::fs::read_to_string(file) else {
            return;
        };
        let results = trx::read(&text);
        let mut summaries: Vec<(usize, Summary)> = Vec::new();
        for result in results {
            let suite = self.assembly(&result.assembly, "", out);
            let summary = match summaries.iter_mut().find(|(s, _)| *s == suite) {
                Some((_, summary)) => summary,
                None => {
                    summaries.push((suite, Summary::default()));
                    &mut summaries.last_mut().expect("just pushed").1
                }
            };
            let outcome = result.outcome.unwrap_or(Outcome::Ignored);
            match outcome {
                Outcome::Passed => summary.passed += 1,
                Outcome::Failed => summary.failed += 1,
                Outcome::Ignored => summary.ignored += 1,
            }
            let assembly = &mut self.assemblies[suite];
            let live = assembly.finished.contains(&result.name);
            // What the output pane shows: the test's own output, then a
            // failure's message and stack as the console prints them.
            let mut text = String::new();
            for part in [
                result.stdout.as_deref(),
                (outcome == Outcome::Failed)
                    .then_some(result.message.as_deref())
                    .flatten(),
                (outcome == Outcome::Failed)
                    .then_some(result.stack.as_deref())
                    .flatten(),
            ]
            .into_iter()
            .flatten()
            {
                let part = part.replace("\r\n", "\n");
                let part = part.trim_end();
                if !part.trim().is_empty() {
                    text.push_str(part);
                    text.push('\n');
                }
            }
            let stdout = (!text.is_empty()).then_some(text);
            if live {
                // A skipped test's reason, which its line did not give.
                if outcome == Outcome::Ignored && result.message.is_some() {
                    out.push(TestEvent::Discovered {
                        suite,
                        name: result.name.clone(),
                        ignored: true,
                        message: result.message.clone(),
                        location: None,
                    });
                }
                if let Some(text) = stdout {
                    out.push(TestEvent::Output {
                        suite,
                        name: result.name.clone(),
                        text,
                    });
                }
            } else {
                assembly.finished.insert(result.name.clone());
                out.push(TestEvent::Finished {
                    suite,
                    name: result.name.clone(),
                    outcome,
                    duration: result.duration,
                    output: stdout,
                    message: (outcome == Outcome::Ignored)
                        .then(|| result.message.clone())
                        .flatten(),
                });
            }
            if outcome == Outcome::Failed {
                let failure = failures::failure(
                    result.message.as_deref().unwrap_or(""),
                    result.stack.as_deref(),
                );
                if let Some(failure) = failure {
                    out.push(TestEvent::Failure {
                        suite,
                        name: result.name.clone(),
                        failure,
                    });
                }
            }
        }
        for (suite, summary) in summaries {
            self.assemblies[suite].open = false;
            out.push(TestEvent::SuiteFinished {
                suite,
                summary,
                listed: false,
            });
        }
        let _ = std::fs::remove_file(file);
    }

    /// The one assembly whose results run now, when only one does: the
    /// live lines name no assembly.
    fn running(&self) -> Option<usize> {
        let mut open = self.assemblies.iter().enumerate().filter(|(_, a)| a.open);
        let (at, _) = open.next()?;
        open.next().is_none().then_some(at)
    }

    fn say(&mut self, words: String, out: &mut Vec<TestEvent>) {
        if !std::mem::replace(&mut self.said, true) {
            out.push(TestEvent::Text {
                stream: Stream::Stderr,
                line: format!("WEEP: {words}"),
            });
        }
    }
}

impl Reader for DotnetReader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        if stream == Stream::Stdout {
            if let Some(rest) = line.strip_prefix("Test run for ") {
                // `<assembly> (.NETCoreApp,Version=v10.0)`
                let (path, framework) = match rest.rsplit_once(" (") {
                    Some((p, f)) => (p, f.trim_end_matches(')')),
                    None => (rest, ""),
                };
                self.assembly(path, &short_framework(framework), &mut out);
            } else if let Some(file) = line.strip_prefix("Results File: ") {
                self.read_trx(Path::new(file.trim()), &mut out);
            } else if let Some((outcome, name, duration)) = result_line(line) {
                if let Some(suite) = self.running().filter(|_| is_full_name(&name)) {
                    let finished = &mut self.assemblies[suite].finished;
                    if finished.insert(name.clone()) {
                        out.push(TestEvent::Finished {
                            suite,
                            name,
                            outcome,
                            duration,
                            output: None,
                            message: None,
                        });
                        return out;
                    }
                }
            }
        }
        out.push(TestEvent::Text {
            stream,
            line: line.to_string(),
        });
        let args = vec!["--project".to_string(), self.target.display().to_string()];
        if let Some(words) =
            rows::restore_words(line, &args).or_else(|| rows::testing_platform_words(line))
        {
            self.say(words, &mut out);
        }
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        let mut left: Vec<PathBuf> = std::fs::read_dir(&self.results)
            .into_iter()
            .flatten()
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "trx"))
            .collect();
        left.sort();
        for file in left {
            self.read_trx(&file, &mut out);
        }
        let _ = std::fs::remove_dir_all(&self.results);
        if self.assemblies.is_empty() {
            // `dotnet test --no-restore` on a project never restored builds
            // nothing and says nothing (SDK 10.0.404: the test SDK's
            // targets come with the restore).
            let project = &self.target;
            let restored = |p: &Path| p.join("obj").join("project.assets.json").is_file();
            let dir = if project.is_dir() {
                Some(project.clone())
            } else {
                project.parent().map(Path::to_path_buf)
            };
            let is_project = project
                .extension()
                .and_then(|e| e.to_str())
                .is_some_and(|e| rows::PROJECT_EXTENSIONS.contains(&e));
            if is_project && dir.as_deref().is_some_and(|d| !restored(d)) {
                let line = format!(
                    "error NETSDK1004: Assets file not found. [{}]",
                    project.display()
                );
                if let Some(words) = rows::restore_words(&line, &[]) {
                    self.say(words, &mut out);
                }
            }
            out.push(TestEvent::BuildFinished { success: false });
        }
        out
    }
}

/// A `dotnet test` run.
#[derive(Clone, Debug, PartialEq)]
pub struct DotnetPlan {
    source: Command,
    command: Command,
    setup: Setup,
    results: PathBuf,
}

/// `command`'s line for the console, from its program and arguments.
fn redisplay(command: &mut Command) {
    command.display = std::iter::once(command.program.as_str())
        .chain(command.args.iter().map(|a| a.as_str()))
        .map(|a| {
            if a.contains([' ', ';', '|', '&']) {
                format!("\"{a}\"")
            } else {
                a.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
}

impl DotnetPlan {
    pub fn new(source: &Command, setup: &Setup) -> DotnetPlan {
        let results = results_dir(&setup.scratch);
        let mut command = source.clone();
        command.args = run_args(&source.args, &results);
        // The reader reads the CLI's and VSTest's English words.
        for (key, value) in [("DOTNET_CLI_UI_LANGUAGE", "en"), ("VSLANG", "1033")] {
            command.env.retain(|(k, _)| k != key);
            command.env.push((key.into(), value.into()));
        }
        redisplay(&mut command);
        DotnetPlan {
            source: source.clone(),
            command,
            setup: setup.clone(),
            results,
        }
    }
}

impl Plan for DotnetPlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        Box::new(DotnetReader::new(
            self.results.clone(),
            self.source.cwd.clone(),
            target(&self.source),
        ))
    }

    fn dialect(&self) -> Dialect {
        DIALECT
    }

    fn reruns_failed(&self) -> bool {
        true
    }

    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>> {
        if failed.is_empty() {
            return None;
        }
        let names: Vec<&str> = failed.iter().map(|t| t.name.as_str()).collect();
        let mut source = self.source.clone();
        source.args = filtered(&self.source.args, &filter_of(&names));
        redisplay(&mut source);
        Some(Box::new(DotnetPlan::new(&source, &self.setup)))
    }

    fn fallback(&self, _tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        None
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        // `--list-tests` prints display names alone, no places.
        None
    }

    fn boxed(&self) -> Box<dyn Plan> {
        // A new results folder for each run.
        Box::new(DotnetPlan::new(&self.source, &self.setup))
    }
}

/// [`Runner::debug_one`]: the run's `dotnet test` as a
/// `dotnet-test-experimental` row (its project, solution or folder, its
/// framework, folder and variables) whose `testId` is the test's method
/// (a theory's row debugs its method's rows, as a rerun runs them).
fn debug_one(origin: &Command, test: &TestId) -> Option<RunConfig> {
    if !is_test(origin) {
        return None;
    }
    let path = origin.args.get(1).filter(|a| !a.starts_with('-')).cloned();
    let framework = origin
        .args
        .iter()
        .position(|a| a == "--framework" || a == "-f")
        .and_then(|i| origin.args.get(i + 1))
        .cloned();
    let id = qualified_name(&test.name);
    let leaf = id.rsplit(['.', '+']).next().unwrap_or(id);
    let mut row = serde_json::json!({
        "type": rows::TEST,
        "name": leaf,
        "testId": id,
        "workingDir": origin.cwd,
    });
    if let Some(path) = path {
        row["path"] = path.into();
    }
    if let Some(tfm) = framework {
        row["targetFramework"] = tfm.into();
    }
    let mut row: RunConfig = serde_json::from_value(row).ok()?;
    row.environment = origin.env.iter().cloned().collect();
    Some(row)
}

/// [`Runner::claims_source`]: a C# or F# file in a test project VSTest
/// runs, with the project's folder.
fn claims_source(file: &SourceFile) -> Option<PathBuf> {
    let project = test_project_of(file)?;
    project.parent().map(Path::to_path_buf)
}

/// The test project of a source file: its project
/// (`crate::dotnet::project_of`), when it is a test project and not one
/// of Microsoft.Testing.Platform's.
fn test_project_of(file: &SourceFile) -> Option<PathBuf> {
    let ext = file.path.extension()?.to_str()?;
    if !matches!(ext, "cs" | "fs") {
        return None;
    }
    let project = rows::project_of(file.path, file.root)?;
    let text = std::fs::read_to_string(&project).ok()?;
    (rows::is_test_project(&text) && rows::testing_platform(&project).is_none()).then_some(project)
}

/// A test's full name from its titles (`weep-syntax`'s `dotnettests`):
/// the outermost type's full name, the nested types' after `+`, the
/// method after `.`; a group's (a type's) without a method.
pub fn source_name(test: &SourceTest) -> Option<String> {
    let (first, rest) = test.titles.split_first()?;
    let mut name = first.text.clone();
    let (types, method) = match (test.group, rest.split_last()) {
        (false, Some((method, types))) => (types, Some(method)),
        (false, None) => return None,
        (true, _) => (rest, None),
    };
    for t in types {
        name.push('+');
        name.push_str(&t.text);
    }
    if let Some(method) = method {
        name.push('.');
        name.push_str(&method.text);
    }
    Some(name)
}

/// [`Runner::from_source`]: a `dotnet-test-experimental` row of the file's
/// project for each test (`testId`, its full name) and each type
/// (`namespace`, the type's full name: the tests whose names start with
/// it).
fn from_source(file: &SourceFile, _dir: &Path, tests: &[SourceTest]) -> Vec<Option<RunConfig>> {
    let Some(project) = test_project_of(file) else {
        return tests.iter().map(|_| None).collect();
    };
    tests
        .iter()
        .map(|test| {
            let name = source_name(test)?;
            let own = test.titles.last()?.text.clone();
            let mut row = rows::test_row(&own, &project, file.root);
            let key = if test.group { "namespace" } else { "testId" };
            row[key] = name.into();
            serde_json::from_value(row).ok()
        })
        .collect()
}

/// `dotnet test` through VSTest, on `dotnet-test-experimental` rows and any
/// command that runs it.
pub const DOTNET_TEST: Runner = Runner {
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
        let fallback = Setup {
            scratch: std::env::temp_dir(),
        };
        let setup = prepared.get::<Setup>().unwrap_or(&fallback);
        Some(Box::new(DotnetPlan::new(command, setup)) as Box<dyn Plan>)
    }),
    debug_one,
    debug_ask: None,
    claims_source,
    from_source,
};
