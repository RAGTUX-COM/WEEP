//! The Go pack's test runner (rung 3, `docs/go.md`, "Rung 3: tests"): `go
//! test -json` behind the seam ([`mod@super::runner`]) as one [`Runner`],
//! `go-test`, the name the language table gives Fleet's `go-test` type.
//!
//! - **The commands.** A run of `go test` the Tests tool follows
//!   ([`is_test`]): Fleet's `go-test` rows (`crate::go_test::test_line`), a
//!   `command` row starting `go test`. A listing (`-list`), a compile
//!   alone (`-c`), the help, or fuzzing (`-fuzz`, which runs until it is
//!   stopped or finds something) stays in a run tab.
//! - **The plan** ([`GoPlan`]): the command with `-json` after `test`:
//!   `test2json`'s events, one JSON object a line on standard output.
//! - **The reader** ([`GoReader`]): each package a suite (its folder the
//!   one its tests' places are read against, its module the row above
//!   it); `run`, `pass`, `fail`, `skip` of each test, subtests at any depth
//!   under the test they ran inside ([`path`], a test that is then also a
//!   container), a benchmark's `ns/op` line as its result, the test's
//!   `output` lines (the framing `=== RUN` and `--- PASS:` lines left out)
//!   on its row; a package's build failure (`build-output`, `build-fail`,
//!   the package's `FailedBuild`) as a failed row of its own
//!   ([`BUILD_FAILED`]) with the compiler's lines and its first place; a
//!   package answered from the cache (`ok … (cached)`) said in its
//!   label; the top-level tests' places read from the package's
//!   `_test.go` files.
//! - **Rerun failed**: the failed suites' packages by import path with
//!   `-run` of the failed tests (`^TestA$/^sub$|…`,
//!   `crate::go_test::run_pattern`), a test left out where one inside it
//!   failed too (running the inner one runs it); a package that did not
//!   build runs whole.
//! - **The gutter**: `func TestX`, `BenchmarkX`, `ExampleX`, `FuzzX` and a
//!   `t.Run` with a literal name in a `_test.go` file of a module
//!   (`weep-syntax`'s `gotests`), as in-memory `go-test` rows.
//!
//! - **Debug one test**, from the Tests tool ([`Runner::debug_one`]): a
//!   `go-test` row of the test's package with `-run` of its anchored name
//!   (`crate::go_test::test_pattern`, the one the gutter's rows and a
//!   rerun use), which the app's debugger starts as Delve's test mode
//!   (`go_debug.rs`), as a gutter icon's row is.

pub mod cover;
pub mod failures;

#[cfg(test)]
mod tests;

use super::event::{Outcome, Stream, Suite, Summary, TestEvent};
use super::failure::{Failure, Location};
use super::runner::{
    Dialect, Func, Plan, Prepared, Reader, Runner, SourceFile, SourceTest, TestId, TestPath,
};
use super::tree::TestTree;
use crate::config::{Command, RunConfig};
use crate::go_test::{self as rows, Module};
use serde_json::Value;
use std::borrow::Cow;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// The runner's name in the language table.
pub const ID: &str = "go-test";

/// The name of the row a package's failed build stands as.
pub const BUILD_FAILED: &str = "(build failed)";
/// The name of the row a package that failed outside any test stands as
/// (its `TestMain`, a crash before the first test, a timeout).
pub const PACKAGE_FAILED: &str = "(package failed)";

/// A program's own name: no folder, no `.exe`.
fn program_name(program: &str) -> &str {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    name.strip_suffix(".exe").unwrap_or(name)
}

/// The arguments of `go test` before `-args` (what follows is the test
/// binary's).
fn own_args(args: &[String]) -> &[String] {
    let end = args.iter().position(|a| a == "-args").unwrap_or(args.len());
    &args[..end]
}

/// Whether an argument is the flag `name` (`-name`, `--name`, `-name=v`,
/// and `-test.name` for a test flag).
fn is_flag(arg: &str, name: &str) -> bool {
    let bare = arg.trim_start_matches('-');
    if !arg.starts_with('-') {
        return false;
    }
    let bare = bare.strip_prefix("test.").unwrap_or(bare);
    bare == name || bare.starts_with(&format!("{name}="))
}

/// [`Runner::is_test`]: `go test`, not a listing, a compile alone, help, or
/// fuzzing.
pub fn is_test(command: &Command) -> bool {
    program_name(&command.program) == "go"
        && command.args.first().is_some_and(|a| a == "test")
        && !own_args(&command.args).iter().any(|a| {
            ["list", "c", "h", "help", "fuzz"]
                .iter()
                .any(|f| is_flag(a, f))
        })
}

/// A `go test` command's arguments in parts: its flags (each with its
/// value), its packages, and `-args` with what follows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Parts {
    pub flags: Vec<Vec<String>>,
    pub packages: Vec<String>,
    pub rest: Vec<String>,
}

/// [`Parts`] of a `go test` command's arguments (`test` first).
pub fn parts(args: &[String]) -> Parts {
    let mut out = Parts::default();
    let mut iter = args.iter().skip(1);
    while let Some(arg) = iter.next() {
        if arg == "-args" {
            out.rest.push(arg.clone());
            out.rest.extend(iter.by_ref().cloned());
            break;
        }
        if !arg.starts_with('-') || arg == "-" {
            out.packages.push(arg.clone());
            continue;
        }
        // The flags read as the run and the debugger read them
        // (`crate::go::takes_value`), with `go test`'s own.
        let mut flag = vec![arg.clone()];
        if crate::go::takes_value(arg, true) {
            flag.extend(iter.next().cloned());
        }
        out.flags.push(flag);
    }
    out
}

/// The arguments of a run WEEP reads: `-json` after `test`, unless there.
pub fn run_args(args: &[String]) -> Vec<String> {
    let mut out = args.to_vec();
    if !own_args(args).iter().any(|a| is_flag(a, "json")) {
        out.insert(1.min(out.len()), "-json".into());
    }
    out
}

/// A test's name in parts: a subtest inside the test it ran in, by each
/// shorter name split at `/` (`TestArea/zero/edge` inside `TestArea/zero`
/// if that ran, else inside `TestArea` as `zero/edge`); the name as it is
/// where none did.
pub fn path(name: &str) -> TestPath {
    let mut within = Vec::new();
    let mut end = name.len();
    while let Some(at) = name[..end].rfind('/') {
        within.push((name[..at].to_string(), name[at + 1..].to_string()));
        end = at;
    }
    TestPath {
        within,
        ..TestPath::plain(name)
    }
}

/// Names as [`path`] reads them; failures from the output
/// ([`failures::from_output`]); `want` on the left; benchmarks in `ns/op`.
pub const DIALECT: Dialect = Dialect {
    path: Func::Static(&path),
    failure: Func::Static(&failures::from_output),
    texts: Func::Static(&failures::texts),
    sides: (Cow::Borrowed("want"), Cow::Borrowed("got")),
    bench_unit: Cow::Borrowed("ns/op"),
};

/// One line of `go test -json`.
#[derive(Debug, Default)]
struct Line {
    action: String,
    package: Option<String>,
    import_path: Option<String>,
    test: Option<String>,
    output: Option<String>,
    elapsed: Option<f64>,
    failed_build: Option<String>,
}

fn line(text: &str) -> Option<Line> {
    if !text.starts_with('{') {
        return None;
    }
    let value: Value = serde_json::from_str(text).ok()?;
    let field = |k: &str| value.get(k).and_then(Value::as_str).map(str::to_string);
    Some(Line {
        action: field("Action")?,
        package: field("Package"),
        import_path: field("ImportPath"),
        test: field("Test"),
        output: field("Output"),
        elapsed: value.get("Elapsed").and_then(Value::as_f64),
        failed_build: field("FailedBuild"),
    })
}

/// A line `testing` frames a test's output with: `=== RUN`, `=== PAUSE`,
/// `=== CONT`, `=== NAME`, `--- PASS:`, `--- FAIL:`, `--- SKIP:`.
fn framing(line: &str) -> bool {
    let t = line.trim_start();
    t.starts_with("=== RUN ")
        || t.starts_with("=== PAUSE ")
        || t.starts_with("=== CONT ")
        || t.starts_with("=== NAME ")
        || t.starts_with("--- PASS: ")
        || t.starts_with("--- FAIL: ")
        || t.starts_with("--- SKIP: ")
}

/// A benchmark's result line: `BenchmarkArea-128 \t 100\t 2.010 ns/op`
/// (and `MB/s`): its name without the `-<procs>`, ns/op, MB/s.
pub fn bench_line(line: &str) -> Option<(String, f64, Option<f64>)> {
    let mut fields = line.split('\t').map(str::trim).filter(|f| !f.is_empty());
    let head = fields.next()?;
    let name = match head.rsplit_once('-') {
        Some((name, procs)) if procs.chars().all(|c| c.is_ascii_digit()) => name,
        _ => head,
    };
    if !name.starts_with("Benchmark") {
        return None;
    }
    let _iterations: u64 = fields.next()?.parse().ok()?;
    let mut ns = None;
    let mut mbs = None;
    for field in fields {
        if let Some(v) = field.strip_suffix(" ns/op") {
            ns = v.trim().parse().ok();
        } else if let Some(v) = field.strip_suffix(" MB/s") {
            mbs = v.trim().parse::<f64>().ok();
        }
    }
    Some((name.to_string(), ns?, mbs.map(|m| m * 1e6 / 1_048_576.0)))
}

/// The tests a package's `_test.go` files declare, each with its place:
/// the top-level ones, `func TestX(`, `BenchmarkX`, `ExampleX`, `FuzzX` at
/// the start of a line, and under each the subtests with a literal name
/// ([`literal_subtests`]), by the name `go test` reports
/// (`TestArea/level_one`).
pub fn declared(dir: &Path) -> HashMap<String, Location> {
    let mut out = HashMap::new();
    let Ok(entries) = std::fs::read_dir(dir) else {
        return out;
    };
    let mut files: Vec<PathBuf> = entries
        .filter_map(Result::ok)
        .map(|e| e.path())
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.ends_with("_test.go"))
        })
        .collect();
    files.sort();
    for file in files {
        let Ok(text) = std::fs::read_to_string(&file) else {
            continue;
        };
        let path = file.display().to_string();
        for (ix, line) in text.lines().enumerate() {
            if let Some(name) = top_level_test(line) {
                out.entry(name.to_string()).or_insert_with(|| Location {
                    path: path.clone(),
                    line: ix as u32 + 1,
                    column: 6,
                });
            }
        }
        for (name, line, column) in literal_subtests(&text) {
            out.entry(name).or_insert_with(|| Location {
                path: path.clone(),
                line,
                column,
            });
        }
    }
    out
}

/// The test a line declares at its start (`func TestX(`), by its name.
fn top_level_test(line: &str) -> Option<&str> {
    let rest = line.strip_prefix("func ")?;
    let end = rest
        .find(|c: char| !(c.is_alphanumeric() || c == '_'))
        .unwrap_or(rest.len());
    let name = &rest[..end];
    let kind = ["Test", "Benchmark", "Example", "Fuzz"]
        .iter()
        .any(|k| name.starts_with(k));
    (kind && rest[end..].starts_with(['(', '['])).then_some(name)
}

/// The subtests of a `_test.go` file's text whose name is written as a
/// string literal, `<x>.Run("name", …)` inside a top-level test, nested to
/// any depth: each by the name `go test` reports it under
/// (`TestNested/level_one/level_two`, blanks as `_`) with the line and
/// column (from 1) of its name's first char. A scan of the text, no
/// parser: comments, strings and runes are stepped over and brackets
/// counted, so a subtest belongs to the `Run` whose call it is written
/// inside. A name built at run time has no place here (the run names it),
/// nor has a literal one written inside such a `Run`; of two literal subtests of one name in one test the first is kept (`go
/// test` reports the second as `name#01`).
pub fn literal_subtests(text: &str) -> Vec<(String, u32, u32)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    // The top-level test the scan is in, and the `Run` calls open around
    // it: each with the bracket depth its call's `(` opened at.
    let mut top: Option<String> = None;
    let mut open: Vec<(usize, Option<String>)> = Vec::new();
    let mut depth = 0usize;
    let (mut line, mut line_start) = (1u32, 0usize);
    let mut at = 0;
    // A string literal starting at `from`: its text and the index after it.
    let literal = |from: usize| -> Option<(String, usize)> {
        match *chars.get(from)? {
            '`' => {
                let len = chars[from + 1..].iter().position(|c| *c == '`')?;
                let end = from + 1 + len;
                Some((chars[from + 1..end].iter().collect(), end + 1))
            }
            '"' => {
                let mut value = String::new();
                let mut i = from + 1;
                loop {
                    match *chars.get(i)? {
                        '"' => return Some((value, i + 1)),
                        '\n' => return None,
                        '\\' => {
                            // The escapes a name is likely to hold; any
                            // other leaves the subtest to the run.
                            match *chars.get(i + 1)? {
                                c @ ('"' | '\\') => value.push(c),
                                _ => return None,
                            }
                            i += 2;
                        }
                        c => {
                            value.push(c);
                            i += 1;
                        }
                    }
                }
            }
            _ => None,
        }
    };
    while at < chars.len() {
        let c = chars[at];
        match c {
            '\n' => {
                line += 1;
                line_start = at + 1;
                if depth == 0 {
                    let rest: String = chars[at + 1..].iter().take_while(|c| **c != '\n').collect();
                    if rest.starts_with("func ") {
                        top = top_level_test(&rest).map(str::to_string);
                        open.clear();
                    }
                }
            }
            '/' if chars.get(at + 1) == Some(&'/') => {
                while at + 1 < chars.len() && chars[at + 1] != '\n' {
                    at += 1;
                }
            }
            '/' if chars.get(at + 1) == Some(&'*') => {
                at += 2;
                while at < chars.len() && !(chars[at] == '*' && chars.get(at + 1) == Some(&'/')) {
                    if chars[at] == '\n' {
                        line += 1;
                        line_start = at + 1;
                    }
                    at += 1;
                }
                at += 1;
            }
            '"' | '\'' => {
                at += 1;
                while at < chars.len() && chars[at] != c && chars[at] != '\n' {
                    if chars[at] == '\\' {
                        at += 1;
                    }
                    at += 1;
                }
                if chars.get(at) == Some(&'\n') {
                    continue;
                }
            }
            '`' => {
                at += 1;
                while at < chars.len() && chars[at] != '`' {
                    if chars[at] == '\n' {
                        line += 1;
                        line_start = at + 1;
                    }
                    at += 1;
                }
            }
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => {
                depth = depth.saturating_sub(1);
                while open.last().is_some_and(|(d, _)| *d >= depth) {
                    open.pop();
                }
            }
            '.' if chars[at + 1..].starts_with(&['R', 'u', 'n', '(']) => {
                let mut from = at + 5;
                while chars.get(from).is_some_and(|c| *c == ' ' || *c == '\t') {
                    from += 1;
                }
                let found = literal(from).filter(|(name, end)| {
                    let next = chars[*end..].iter().find(|c| !c.is_whitespace());
                    !name.is_empty() && !name.contains('\n') && next == Some(&',')
                });
                // A `Run` named at run time (a table's row) is the run's to
                // name: what is written inside it has no name here.
                let known = open.iter().all(|(_, name)| name.is_some());
                let name = found.map(|(name, _)| crate::go_test::reported_name(&name));
                if let (Some(top), Some(name), true) = (&top, &name, known) {
                    let mut full = top.clone();
                    for outer in open.iter().filter_map(|(_, name)| name.as_ref()) {
                        full.push('/');
                        full.push_str(outer);
                    }
                    full.push('/');
                    full.push_str(name);
                    out.push((full, line, (from + 1 - line_start) as u32 + 1));
                }
                // The call's `(` is the next bracket counted.
                open.push((depth, name));
                // The `(` itself is counted at its own turn.
                at += 3;
            }
            _ => {}
        }
        at += 1;
    }
    out
}

/// One package of the run.
#[derive(Debug)]
struct Package {
    info: Suite,
    /// Its suite was said to the tree.
    said: bool,
    /// Its `_test.go` files' tests, read at its first test.
    declared: Option<HashMap<String, Location>>,
    summary: Summary,
    /// A test of it ran.
    tests: bool,
    /// Its package-level output, for a failure outside any test.
    output: String,
    /// The tests started and not ended: a benchmark has no `pass` of its
    /// own (its `ns/op` line is its result; one that only runs others has
    /// none at all).
    open: Vec<String>,
}

/// Reads a `go test -json` run.
#[derive(Debug)]
pub struct GoReader {
    /// The folder `go test` ran in.
    cwd: PathBuf,
    modules: Option<Vec<Module>>,
    packages: Vec<Package>,
    /// `build-output` lines by import path, until the package's end.
    builds: HashMap<String, Vec<String>>,
    /// A package started.
    started: bool,
}

impl GoReader {
    pub fn new(cwd: PathBuf) -> GoReader {
        GoReader {
            cwd,
            modules: None,
            packages: Vec::new(),
            builds: HashMap::new(),
            started: false,
        }
    }

    fn modules(&mut self) -> &[Module] {
        let cwd = &self.cwd;
        self.modules.get_or_insert_with(|| rows::modules_of(cwd))
    }

    /// The package's suite number, made when new.
    fn package(&mut self, import: &str) -> usize {
        if let Some(at) = self.packages.iter().position(|p| p.info.name == import) {
            return at;
        }
        let modules = self.modules().to_vec();
        let module = modules
            .iter()
            .filter(|m| import == m.path || import.starts_with(&format!("{}/", m.path)))
            .max_by_key(|m| m.path.len());
        let (above, label) = match module {
            Some(m) if import == m.path => (vec![m.path.clone()], m.path.clone()),
            Some(m) => (vec![m.path.clone()], import[m.path.len() + 1..].to_string()),
            None => (Vec::new(), import.to_string()),
        };
        let info = Suite {
            above,
            name: import.to_string(),
            kind: Cow::Borrowed(""),
            label,
            dir: rows::package_dir(&modules, import),
        };
        self.packages.push(Package {
            info,
            said: false,
            declared: None,
            summary: Summary::default(),
            tests: false,
            output: String::new(),
            open: Vec::new(),
        });
        self.packages.len() - 1
    }

    /// The package's suite, said to the tree first when it was not.
    fn say(&mut self, at: usize, out: &mut Vec<TestEvent>) {
        let package = &mut self.packages[at];
        if !package.said {
            package.said = true;
            out.push(TestEvent::Suite {
                suite: at,
                info: package.info.clone(),
            });
            out.push(TestEvent::SuiteStarted {
                suite: at,
                test_count: 0,
            });
        }
    }

    /// A row of its own for what failed outside any test.
    fn failed_row(
        &mut self,
        at: usize,
        name: &str,
        text: String,
        failure: Failure,
    ) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.say(at, &mut out);
        self.packages[at].summary.failed += 1;
        out.push(TestEvent::Finished {
            suite: at,
            name: name.to_string(),
            outcome: Outcome::Failed,
            duration: None,
            output: Some(text),
            message: None,
        });
        out.push(TestEvent::Failure {
            suite: at,
            name: name.to_string(),
            failure,
        });
        out
    }

    fn on_package_end(&mut self, at: usize, l: &Line, out: &mut Vec<TestEvent>) {
        let elapsed = l.elapsed.map(Duration::from_secs_f64);
        // A benchmark that ran others and gave no result of its own ends
        // with its package.
        let open = std::mem::take(&mut self.packages[at].open);
        for name in open.into_iter().filter(|n| n.starts_with("Benchmark")) {
            let outcome = if l.action == "fail" {
                Outcome::Failed
            } else {
                Outcome::Passed
            };
            out.push(TestEvent::Finished {
                suite: at,
                name,
                outcome,
                duration: None,
                output: None,
                message: None,
            });
        }
        if let Some(build) = &l.failed_build {
            let key = build.split(" [").next().unwrap_or(build).to_string();
            let lines = self
                .builds
                .remove(build)
                .or_else(|| self.builds.remove(&key))
                .unwrap_or_default();
            let lines: Vec<String> = lines.into_iter().filter(|l| !l.starts_with("# ")).collect();
            // The compiler's places are against the folder `go test` ran in.
            let location = lines.iter().find_map(|line| {
                let place = Location::parse(line.split(": ").next()?)?;
                let path = Path::new(&place.path);
                let path = if path.is_absolute() {
                    path.to_path_buf()
                } else {
                    self.cwd.join(path)
                };
                Some(Location {
                    path: path.display().to_string(),
                    ..place
                })
            });
            let message = lines
                .first()
                .cloned()
                .unwrap_or_else(|| "The package did not build".into());
            let text = lines.join("\n");
            out.extend(self.failed_row(
                at,
                BUILD_FAILED,
                text,
                Failure {
                    location,
                    message,
                    comparison: None,
                },
            ));
        } else if l.action == "fail" && !self.packages[at].tests {
            let text = self.packages[at].output.trim_end().to_string();
            let failure = failures::from_output(&text, None).unwrap_or(Failure {
                location: None,
                message: text
                    .lines()
                    .next()
                    .unwrap_or("The package failed")
                    .to_string(),
                comparison: None,
            });
            out.extend(self.failed_row(at, PACKAGE_FAILED, text, failure));
        }
        if self.packages[at].said {
            let package = &mut self.packages[at];
            let summary = Summary {
                duration: elapsed,
                ..package.summary.clone()
            };
            out.push(TestEvent::SuiteFinished {
                suite: at,
                summary,
                listed: false,
            });
        }
    }

    fn on_line(&mut self, l: Line, out: &mut Vec<TestEvent>) {
        if l.action == "build-output" {
            if let (Some(key), Some(text)) = (&l.import_path, &l.output) {
                let text = text.trim_end_matches('\n');
                self.builds
                    .entry(key.clone())
                    .or_default()
                    .push(text.to_string());
                out.push(TestEvent::Text {
                    stream: Stream::Stderr,
                    line: text.to_string(),
                });
            }
            return;
        }
        let Some(import) = l.package.clone() else {
            return;
        };
        if !std::mem::replace(&mut self.started, true) {
            out.push(TestEvent::BuildFinished { success: true });
        }
        let at = self.package(&import);
        let Some(name) = l.test.clone() else {
            // The package's own lines.
            match l.action.as_str() {
                "start" => {
                    // Its label without a cached mark of an earlier run.
                    let package = &mut self.packages[at];
                    package.summary = Summary::default();
                    package.tests = false;
                    package.output.clear();
                    package.open.clear();
                    if package.said {
                        out.push(TestEvent::Suite {
                            suite: at,
                            info: package.info.clone(),
                        });
                    }
                }
                "output" => {
                    let text = l.output.as_deref().unwrap_or("").trim_end_matches('\n');
                    let cached = text.starts_with("ok ") && text.trim_end().ends_with("(cached)");
                    if cached && self.packages[at].said {
                        let mut info = self.packages[at].info.clone();
                        info.label = format!("{} (cached)", info.label);
                        out.push(TestEvent::Suite { suite: at, info });
                    }
                    let package = &mut self.packages[at];
                    package.output.push_str(text);
                    package.output.push('\n');
                    out.push(TestEvent::Text {
                        stream: Stream::Stdout,
                        line: text.to_string(),
                    });
                }
                "pass" | "fail" | "skip" => self.on_package_end(at, &l, out),
                _ => {}
            }
            return;
        };
        self.say(at, out);
        match l.action.as_str() {
            "run" => {
                self.packages[at].tests = true;
                self.packages[at].open.push(name.clone());
                // A top-level test's place, and a literal subtest's own
                // (`t.Run("name", …)`'s line); one named at run time has
                // none and opens its test's.
                {
                    let dir = self.packages[at].info.dir.clone();
                    let declared = self.packages[at]
                        .declared
                        .get_or_insert_with(|| dir.as_deref().map(declared).unwrap_or_default());
                    if let Some(location) = declared.get(&name) {
                        out.push(TestEvent::Discovered {
                            suite: at,
                            name: name.clone(),
                            ignored: false,
                            message: None,
                            location: Some(location.clone()),
                        });
                    }
                }
                out.push(TestEvent::Started { suite: at, name });
            }
            "output" => {
                let text = l.output.as_deref().unwrap_or("");
                let bare = text.trim_end_matches('\n');
                if let Some((bench, ns, mbs)) = bench_line(bare) {
                    if bench == name {
                        self.packages[at].summary.passed += 1;
                        self.packages[at].open.retain(|n| *n != name);
                        out.push(TestEvent::Bench {
                            suite: at,
                            name: name.clone(),
                            median: ns,
                            deviation: 0.0,
                            mib_per_second: mbs,
                        });
                    }
                }
                if framing(bare) || bare.trim() == name {
                    return;
                }
                out.push(TestEvent::Output {
                    suite: at,
                    name,
                    text: text.to_string(),
                });
            }
            "pass" | "fail" | "skip" => {
                let outcome = match l.action.as_str() {
                    "pass" => Outcome::Passed,
                    "fail" => Outcome::Failed,
                    _ => Outcome::Ignored,
                };
                self.packages[at].open.retain(|n| *n != name);
                let summary = &mut self.packages[at].summary;
                match outcome {
                    Outcome::Passed => summary.passed += 1,
                    Outcome::Failed => summary.failed += 1,
                    Outcome::Ignored => summary.ignored += 1,
                }
                out.push(TestEvent::Finished {
                    suite: at,
                    name,
                    outcome,
                    duration: l.elapsed.map(Duration::from_secs_f64),
                    output: None,
                    message: None,
                });
            }
            _ => {}
        }
    }
}

impl Reader for GoReader {
    fn feed(&mut self, stream: Stream, text: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        match (stream, line(text)) {
            (Stream::Stdout, Some(l)) => self.on_line(l, &mut out),
            _ => out.push(TestEvent::Text {
                stream,
                line: text.to_string(),
            }),
        }
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        if !self.started {
            // `go` refused before any package (no module, a bad flag).
            return vec![TestEvent::BuildFinished { success: false }];
        }
        Vec::new()
    }
}

/// A `go test -json` run.
#[derive(Clone, Debug, PartialEq)]
pub struct GoPlan {
    source: Command,
    command: Command,
}

/// `command`'s line for the console, from its program and arguments.
fn redisplay(command: &mut Command) {
    command.display = std::iter::once(command.program.as_str())
        .chain(command.args.iter().map(|a| a.as_str()))
        .map(|a| {
            if a.is_empty() || a.contains([' ', '|', '&', '$', '^', '*', '(', ')', '\'', '"']) {
                format!("'{}'", a.replace('\'', "'\\''"))
            } else {
                a.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
}

impl GoPlan {
    pub fn new(source: &Command) -> GoPlan {
        let mut command = source.clone();
        command.args = run_args(&source.args);
        redisplay(&mut command);
        GoPlan {
            source: source.clone(),
            command,
        }
    }
}

/// The failed tests worth running again: a test inside which another
/// failed test ran is left out (running the inner one runs it).
fn innermost<'a>(names: &[&'a str]) -> Vec<&'a str> {
    names
        .iter()
        .copied()
        .filter(|n| {
            !names
                .iter()
                .any(|m| m.len() > n.len() && m.starts_with(n) && m[n.len()..].starts_with('/'))
        })
        .collect()
}

/// The arguments of a rerun of `failed`: the source's flags without its
/// `-run`, the failed tests' packages by import path, `-run` of them; a
/// package that failed to build (or outside its tests) makes the rerun
/// take its packages whole.
pub fn rerun_args(source: &[String], failed: &[TestId]) -> Option<Vec<String>> {
    if failed.is_empty() {
        return None;
    }
    let parts = parts(source);
    let mut packages: Vec<String> = Vec::new();
    for test in failed {
        if !packages.contains(&test.suite.name) {
            packages.push(test.suite.name.clone());
        }
    }
    let whole = failed
        .iter()
        .any(|t| t.name == BUILD_FAILED || t.name == PACKAGE_FAILED);
    let mut args = vec!["test".to_string()];
    for flag in &parts.flags {
        if !is_flag(&flag[0], "run") {
            args.extend(flag.iter().cloned());
        }
    }
    args.extend(packages);
    if !whole {
        let names: Vec<&str> = failed.iter().map(|t| t.name.as_str()).collect();
        args.extend(["-run".to_string(), rows::run_pattern(&innermost(&names))]);
    }
    args.extend(parts.rest);
    Some(args)
}

impl Plan for GoPlan {
    fn command(&self) -> &Command {
        &self.command
    }

    fn source(&self) -> &Command {
        &self.source
    }

    fn reader(&self) -> Box<dyn Reader> {
        Box::new(GoReader::new(self.source.cwd.clone()))
    }

    fn dialect(&self) -> Dialect {
        DIALECT
    }

    fn reruns_failed(&self) -> bool {
        true
    }

    fn rerun_failed(&self, failed: &[TestId]) -> Option<Box<dyn Plan>> {
        let mut source = self.source.clone();
        source.args = rerun_args(&self.source.args, failed)?;
        redisplay(&mut source);
        Some(Box::new(GoPlan::new(&source)))
    }

    fn fallback(&self, _tree: &TestTree) -> Option<(Box<dyn Plan>, String)> {
        None
    }

    fn list(&self) -> Option<Box<dyn Plan>> {
        // `go test -list` names the top-level tests alone, with no place;
        // the places come from the files at the first run.
        None
    }

    fn boxed(&self) -> Box<dyn Plan> {
        Box::new(self.clone())
    }
}

/// [`Runner::claims_source`]: a `_test.go` file in a module inside the
/// workspace, with the module's folder.
fn claims_source(file: &SourceFile) -> Option<PathBuf> {
    let name = file.path.file_name()?.to_str()?;
    if !name.ends_with("_test.go") {
        return None;
    }
    let module = rows::module_of(file.path.parent()?)?;
    module.dir.starts_with(file.root).then_some(module.dir)
}

/// A gutter test's full name as `go test` reports it: the function's name,
/// then each `t.Run` name with its blanks made `_`.
pub fn source_name(test: &SourceTest) -> Option<String> {
    let (first, rest) = test.titles.split_first()?;
    let mut name = first.text.clone();
    for title in rest {
        name.push('/');
        name.push_str(&rows::reported_name(&title.text));
    }
    Some(name)
}

/// [`Runner::from_source`]: a `go-test` row of the file's package for each
/// test: `-run` of its name (a benchmark `-run '^$'` and `-bench` of its
/// name; an example and a fuzz target's seed corpus run as tests), in the
/// module's folder.
fn from_source(file: &SourceFile, dir: &Path, tests: &[SourceTest]) -> Vec<Option<RunConfig>> {
    let package = file.path.parent().unwrap_or(dir);
    let arg = rows::package_arg(package, dir);
    tests
        .iter()
        .map(|test| {
            let name = source_name(test)?;
            let pattern = rows::test_pattern(&name);
            let shown = if arg == "." {
                name.clone()
            } else {
                format!("{name} ({})", &arg[2..])
            };
            let row = if name.starts_with("Benchmark") {
                rows::test_row(
                    &shown,
                    dir,
                    file.root,
                    &arg,
                    Some("^$"),
                    Some(&format!("-bench={pattern}")),
                )
            } else {
                rows::test_row(&shown, dir, file.root, &arg, Some(&pattern), None)
            };
            serde_json::from_value(row).ok()
        })
        .collect()
}

/// The flags of a `go test` line that are no build flag: `go test`'s own
/// and the test binary's, which a one-test debug row leaves out.
const NOT_BUILD: &[&str] = &[
    "json",
    "cover",
    "covermode",
    "coverpkg",
    "exec",
    "vet",
    "c",
    "o",
    "args",
];

/// [`Runner::debug_one`]: a `go-test` row that runs the one test of its
/// package (a benchmark with `-run '^$'` and `-bench` of it), its pattern
/// [`rows::test_pattern`]'s, with the run's build flags (`-tags`, `-race`)
/// in the run's folder and variables. The app's debugger launches it
/// (Delve's `test` mode); a package's build or its failure outside a test
/// is no test to debug.
fn debug_one(origin: &Command, test: &TestId) -> Option<RunConfig> {
    if test.name == BUILD_FAILED || test.name == PACKAGE_FAILED || test.name.is_empty() {
        return None;
    }
    let modules = rows::modules_of(&origin.cwd);
    let dir = rows::package_dir(&modules, &test.suite.name)?;
    let package = if dir.starts_with(&origin.cwd) {
        rows::package_arg(&dir, &origin.cwd)
    } else {
        dir.display().to_string()
    };
    let mut build: Vec<String> = parts(&origin.args)
        .flags
        .into_iter()
        .filter(|flag| {
            crate::go::flag_name(&flag[0], true).is_some_and(|name| {
                !crate::go::TEST_BINARY_FLAGS.contains(&name) && !NOT_BUILD.contains(&name)
            })
        })
        .flatten()
        .collect();
    build.push(package);
    let pattern = rows::test_pattern(&test.name);
    let leaf = test.name.rsplit('/').next().unwrap_or(&test.name);
    let (run, params) = if test.name.starts_with("Benchmark") {
        ("^$".to_string(), Some(format!("-bench={pattern}")))
    } else {
        (pattern, None)
    };
    let mut row = serde_json::json!({
        "type": rows::TEST,
        "name": leaf,
        "workingDir": origin.cwd.display().to_string(),
        "buildParams": build,
        "testRunPattern": run,
    });
    if let Some(params) = params {
        row["testRunParams"] = params.into();
    }
    let mut row: RunConfig = serde_json::from_value(row).ok()?;
    row.environment = origin.env.iter().cloned().collect();
    Some(row)
}

/// `go test -json`, on `go-test` rows and any command that runs `go
/// test`.
pub const GO_TEST: Runner = Runner {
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
        Some(Box::new(GoPlan::new(command)) as Box<dyn Plan>)
    }),
    debug_one,
    debug_ask: None,
    claims_source,
    from_source,
};
