//! What the Java and Kotlin pack's two test runners share (rung 3,
//! `docs/java.md`, "Rung 3: tests"): Gradle's ([`super::gradle`]) and
//! Maven Surefire's ([`super::surefire`]) tests are the same JVM tests of
//! the same frameworks (JUnit 5 and 4, TestNG, `kotlin.test`), so they are
//! named, placed and explained here once.
//!
//! - **A test's name** ([`full_name`]) is its class's binary name, `#`,
//!   and the name the build tool reports: `demo.CalcTest#doubles()`
//!   (Gradle's JUnit 5 names carry their parameter list, Surefire's do
//!   not), `demo.CalcTest$Negative#halvesDown()` in a nested class,
//!   `demo.CalcTest#positive(int)[2]` for a parameterized test's second
//!   invocation, `demo.CalcTest#roundTrip[0](1)` for TestNG's. No class
//!   name holds a `#`, so the name splits back exactly; it is also the
//!   form JUnit and Surefire select a method by.
//! - **Its row** ([`path`]): its suite is its outermost class; a nested
//!   class is a group, a parameterized test's invocations are rows under
//!   their method's; a display name the run gave (`@DisplayName`, an
//!   invocation's `[2] 2`) is the row's words ([`Displays`]).
//! - **Why it failed** ([`failure`]): the two sides from the framework's
//!   own (Gradle's failure details) or from its message (`expected: <a>
//!   but was: <b>`, JUnit 4's `expected:<a> but was:<b>`, TestNG's
//!   `expected [a] but found [b]`), the place from the stack trace's frame
//!   in the test's class, found in the project's source folders.
//! - **Its place** ([`Sources`]): the test's method in its class's file
//!   (Java or Kotlin), for the tree's jump.
//! - **JUnit's XML** ([`xml_cases`]): Surefire's reports and Gradle's
//!   `build/test-results` (its fallback), the same format.

use super::cc::xml::{tokens, Token};
use super::event::Outcome;
use super::failure::{Assertion, Comparison, Failure, Location};
use super::runner::TestPath;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::Duration;

/// A test's name: its class's binary name, `#`, the build tool's own.
pub fn full_name(class: &str, name: &str) -> String {
    format!("{class}#{name}")
}

/// A full name's class and the build tool's name.
pub fn split(full: &str) -> (&str, &str) {
    full.split_once('#').unwrap_or(("", full))
}

/// The outermost class of a binary name: `demo.A` of `demo.A$B`.
pub fn top_class(class: &str) -> &str {
    class.split('$').next().unwrap_or(class)
}

/// A class's own name: `A` of `demo.A`, `B` of `demo.A$B`.
pub fn simple_name(class: &str) -> &str {
    let tail = class.rsplit('.').next().unwrap_or(class);
    tail.rsplit('$').next().unwrap_or(tail)
}

/// A test's method as a filter takes it: the name without its parameter
/// list or invocation (`positive` of `positive(int)[2]`, `roundTrip` of
/// `roundTrip[0](1)`).
pub fn method(name: &str) -> &str {
    let end = name.find(['(', '[']).unwrap_or(name.len());
    name[..end].trim_end()
}

/// The display names a run gave its tests, by full name, where they are
/// not the names: what a row shows. Shared by a plan's reader, which
/// learns them, and its dialect, which shows them (a rerun's plan keeps
/// its run's).
#[derive(Clone, Debug, Default)]
pub struct Displays(Arc<Mutex<HashMap<String, String>>>);

impl Displays {
    /// Keeps `display` for the test `full` when it says more than its
    /// name.
    pub fn learn(&self, full: &str, display: &str) {
        let (_, name) = split(full);
        let plain = display.trim();
        if plain.is_empty() || plain == name || plain == method(name) {
            return;
        }
        if let Ok(mut map) = self.0.lock() {
            map.insert(full.to_string(), plain.to_string());
        }
    }

    fn get(&self, full: &str) -> Option<String> {
        self.0.lock().ok()?.get(full).cloned()
    }

    /// A test's name in parts, its display name as its row's words
    /// ([`path`]).
    pub fn path(&self, full: &str) -> TestPath {
        let mut path = path(full);
        if let Some(display) = self.get(full) {
            path.leaf = display;
        }
        path
    }
}

/// A test's name in parts: the classes inside its outermost one as
/// groups, a parameterized test's method as the group of its invocations
/// (`positive(int)` over `[2]`), the name as its row's words.
pub fn path(full: &str) -> TestPath {
    let (class, name) = split(full);
    let mut groups: Vec<String> = class.split('$').skip(1).map(str::to_string).collect();
    // JUnit 5's invocation: `<method>(<types>)[<n>]`.
    let leaf = match name.rfind(")[") {
        Some(at) if name.ends_with(']') => {
            groups.push(name[..=at].to_string());
            name[at + 1..].to_string()
        }
        _ => name.to_string(),
    };
    TestPath {
        groups,
        leaf,
        location: None,
        within: Vec::new(),
    }
}

/// One failure of a test as a build tool hands it over.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Thrown {
    pub message: String,
    /// The exception's class.
    pub kind: String,
    pub stack: String,
    /// The framework's own two sides, where it gave them (Gradle's
    /// failure details).
    pub expected: Option<String>,
    pub actual: Option<String>,
}

/// What a failed test's pane shows of its failures: each one's stack
/// trace (its first line the exception and message), else its class and
/// message.
pub fn failure_text(thrown: &[Thrown]) -> String {
    let mut out = String::new();
    for t in thrown {
        let text = if t.stack.trim().is_empty() {
            match t.message.trim() {
                "" => t.kind.clone(),
                m => format!("{}: {m}", t.kind),
            }
        } else {
            t.stack.trim_end().to_string()
        };
        out.push_str(&text);
        out.push('\n');
    }
    out
}

/// The two sides an assertion's message prints, and its own words before
/// them: JUnit 5's `msg ==> expected: <a> but was: <b>`, JUnit 4's `msg
/// expected:<a> but was:<b>`, TestNG's `msg expected [a] but found [b]`.
pub fn comparison(message: &str) -> Option<Comparison> {
    const FORMS: [(&str, &str, &str, &str); 3] = [
        ("expected: <", "> but was: <", ">", " ==>"),
        ("expected:<", "> but was:<", ">", ""),
        ("expected [", "] but found [", "]", ""),
    ];
    for (open, middle, close, joint) in FORMS {
        let Some(start) = message.find(open) else {
            continue;
        };
        let rest = &message[start + open.len()..];
        let Some(mid) = rest.find(middle) else {
            continue;
        };
        let after = &rest[mid + middle.len()..];
        let Some(end) = after.rfind(close) else {
            continue;
        };
        let note = message[..start].trim();
        let note = note.strip_suffix(joint.trim()).unwrap_or(note).trim();
        return Some(Comparison {
            kind: Assertion::Eq,
            left: rest[..mid].to_string(),
            right: after[..end].to_string(),
            message: (!note.is_empty()).then(|| note.to_string()),
        });
    }
    None
}

/// One frame of a stack trace: `at app//demo.CalcTest.strings(CalcTest.java:27)`
/// as its class, its file and its line.
pub fn frame(line: &str) -> Option<(String, String, u32)> {
    let rest = line.trim().strip_prefix("at ")?;
    let (call, place) = rest.split_once('(')?;
    // A module or class loader before a `/`: `java.base@21/`, `app//`.
    let call = call.rsplit('/').next().unwrap_or(call);
    let (class, _method) = call.rsplit_once('.')?;
    let (file, number) = place.trim_end_matches(')').rsplit_once(':')?;
    Some((class.to_string(), file.to_string(), number.parse().ok()?))
}

/// A project's folder as the build tool says it, its links followed, in the
/// spelling of `cwd`, the folder the tool ran in: a workspace opened
/// through a link (macOS' `/tmp` and `/var` are links into `/private`) has
/// its files under the link's name, and Gradle names them by the real
/// one. A folder beside `cwd` (another project of the build) is spelled
/// from the nearest folder above both.
pub fn spelled(dir: &Path, cwd: &Path) -> PathBuf {
    cwd.ancestors()
        .find_map(|above| {
            let real = weep_toolchain::drive_path(std::fs::canonicalize(above).ok()?);
            let rest = dir.strip_prefix(real).ok()?;
            Some(if rest.as_os_str().is_empty() {
                above.to_path_buf()
            } else {
                above.join(rest)
            })
        })
        .unwrap_or_else(|| dir.to_path_buf())
}

/// The folders a project keeps its sources in: `src/<set>/<language>`
/// below its folder (Gradle's and Maven's conventions).
pub fn source_roots(project: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let Ok(sets) = std::fs::read_dir(project.join("src")) else {
        return out;
    };
    let mut sets: Vec<PathBuf> = sets.filter_map(Result::ok).map(|e| e.path()).collect();
    // Tests first: they are what the runs name.
    sets.sort_by_key(|p| {
        let name = p.file_name().and_then(|n| n.to_str()).unwrap_or("");
        (
            !name.to_ascii_lowercase().contains("test"),
            name.to_string(),
        )
    });
    for set in sets {
        for language in ["java", "kotlin", "groovy", "scala"] {
            let dir = set.join(language);
            if dir.is_dir() {
                out.push(dir);
            }
        }
    }
    out
}

/// The file a frame of `class` in `file` stands in: the class's package's
/// folder in one of the project's source folders.
pub fn source_file(project: &Path, class: &str, file: &str) -> Option<PathBuf> {
    let package = class.rsplit_once('.').map(|(p, _)| p).unwrap_or("");
    let relative: PathBuf = package.split('.').filter(|p| !p.is_empty()).collect();
    source_roots(project)
        .into_iter()
        .map(|root| root.join(&relative).join(file))
        .find(|p| p.is_file())
}

/// Why a test failed: the first of its failures, the two sides from the
/// framework where it gave them, else from the message; the place the
/// first frame in the test's own class (else in any class of the
/// project), found under `project`.
pub fn failure(thrown: &[Thrown], class: &str, project: Option<&Path>) -> Option<Failure> {
    let first = thrown.first()?;
    let message = first.message.trim();
    let assertion_words = message.to_string();
    let comparison = match (&first.expected, &first.actual) {
        (Some(left), Some(right)) => Some(Comparison {
            kind: Assertion::Eq,
            left: left.clone(),
            right: right.clone(),
            message: comparison(message).and_then(|c| c.message),
        }),
        _ => comparison(message),
    };
    let location = project.and_then(|project| place(&first.stack, class, project));
    let words = if comparison.is_some() || is_assertion(&first.kind) {
        assertion_words
    } else if message.is_empty() {
        first.kind.clone()
    } else {
        format!("{}: {message}", first.kind)
    };
    Some(Failure {
        location,
        message: words,
        comparison,
    })
}

/// An exception of an assertion library, whose message says it all.
fn is_assertion(kind: &str) -> bool {
    kind.ends_with("AssertionError")
        || kind.ends_with("AssertionFailedError")
        || kind.ends_with("ComparisonFailure")
}

/// The place of a stack trace's frame in `class` (or a class inside it),
/// else of its first frame whose file is in the project.
pub fn place(stack: &str, class: &str, project: &Path) -> Option<Location> {
    let top = top_class(class);
    let frames: Vec<(String, String, u32)> = stack.lines().filter_map(frame).collect();
    let own = frames
        .iter()
        .find(|(c, _, _)| top_class(c) == top)
        .and_then(|f| located(f, project));
    own.or_else(|| frames.iter().find_map(|f| located(f, project)))
}

fn located((class, file, line): &(String, String, u32), project: &Path) -> Option<Location> {
    let path = source_file(project, class, file)?;
    Some(Location {
        path: path.display().to_string(),
        line: *line,
        column: 1,
    })
}

/// The methods the source of a class declares, each with its place: what
/// a run's rows jump to. Read from the files as text, once a class.
#[derive(Debug, Default)]
pub struct Sources {
    /// By outermost class: its methods' places.
    read: HashMap<(PathBuf, String), HashMap<String, Location>>,
}

impl Sources {
    /// The place of test `name` of `class` in `project`'s sources.
    pub fn place(&mut self, project: &Path, class: &str, name: &str) -> Option<Location> {
        let top = top_class(class).to_string();
        let key = (project.to_path_buf(), top.clone());
        let methods = self
            .read
            .entry(key)
            .or_insert_with(|| declared(project, &top));
        methods.get(method(name)).cloned()
    }
}

/// The file of an outermost class: `<package>/<Name>.java` or `.kt` in a
/// source folder, else a Kotlin file of the package's folder that
/// declares the class.
pub fn class_file(project: &Path, class: &str) -> Option<PathBuf> {
    let simple = simple_name(class);
    let package = class.rsplit_once('.').map(|(p, _)| p).unwrap_or("");
    let relative: PathBuf = package.split('.').filter(|p| !p.is_empty()).collect();
    let roots = source_roots(project);
    for root in &roots {
        for ext in ["java", "kt", "groovy"] {
            let path = root.join(&relative).join(format!("{simple}.{ext}"));
            if path.is_file() {
                return Some(path);
            }
        }
    }
    let wanted = format!("class {simple}");
    for root in &roots {
        let Ok(entries) = std::fs::read_dir(root.join(&relative)) else {
            continue;
        };
        let mut files: Vec<PathBuf> = entries
            .filter_map(Result::ok)
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|e| e == "kt"))
            .collect();
        files.sort();
        for file in files {
            let declares = std::fs::read_to_string(&file).is_ok_and(|text| {
                text.lines().any(|l| {
                    l.find(&wanted).is_some_and(|at| {
                        !l[at + wanted.len()..]
                            .chars()
                            .next()
                            .is_some_and(|c| c.is_alphanumeric() || c == '_')
                    })
                })
            });
            if declares {
                return Some(file);
            }
        }
    }
    None
}

/// The methods and functions a class's file declares, by name, each at
/// its name: `void name(`, `fun name(`, ``fun `a name`(``. The first of
/// a name wins.
pub fn declared(project: &Path, class: &str) -> HashMap<String, Location> {
    let mut out = HashMap::new();
    let Some(file) = class_file(project, class) else {
        return out;
    };
    let Ok(text) = std::fs::read_to_string(&file) else {
        return out;
    };
    for (ix, line) in text.lines().enumerate() {
        if let Some((name, column)) = declared_name(line) {
            out.entry(name).or_insert_with(|| Location {
                path: file.display().to_string(),
                line: ix as u32 + 1,
                column: column as u32 + 1,
            });
        }
    }
    out
}

/// The method a line declares and the byte its name starts at.
fn declared_name(line: &str) -> Option<(String, usize)> {
    // Kotlin: `fun name(` or ``fun `a name`(``.
    if let Some(at) = line.find("fun ") {
        let before = &line[..at];
        if before.trim().is_empty() || before.ends_with(' ') {
            let rest = &line[at + 4..];
            let start = at + 4 + (rest.len() - rest.trim_start().len());
            let rest = rest.trim_start();
            if let Some(ticked) = rest.strip_prefix('`') {
                let end = ticked.find('`')?;
                return ticked[end + 1..]
                    .trim_start()
                    .starts_with('(')
                    .then(|| (ticked[..end].to_string(), start));
            }
            let name: String = rest
                .chars()
                .take_while(|c| c.is_alphanumeric() || *c == '_')
                .collect();
            if !name.is_empty() && rest[name.len()..].trim_start().starts_with('(') {
                return Some((name, start));
            }
        }
    }
    // Java: `void name(` (a test returns nothing; a TestFactory returns a
    // stream or collection, found through its `(` after a type).
    let open = line.find('(')?;
    let head = line[..open].trim_end();
    let name_start = head
        .rfind(|c: char| !(c.is_alphanumeric() || c == '_'))
        .map_or(0, |i| i + 1);
    let name = &head[name_start..];
    let before = head[..name_start].trim_end();
    let typed = before.ends_with("void")
        || before.ends_with('>')
        || before
            .rsplit(' ')
            .next()
            .is_some_and(|w| w.starts_with(char::is_uppercase));
    let statement = ["return", "new", "=", "."]
        .iter()
        .any(|w| before.ends_with(w) || before.contains(" = "));
    (!name.is_empty()
        && name.starts_with(|c: char| c.is_alphabetic() || c == '_')
        && typed
        && !statement
        && !line.trim_start().starts_with("//"))
    .then(|| (name.to_string(), name_start))
}

/// One test case of a JUnit XML report.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Case {
    /// The binary name of its class (`classname`).
    pub class: String,
    pub name: String,
    pub time: Option<Duration>,
    pub outcome: Option<Outcome>,
    /// Its failure or error; a skipped one's reason is its `message`.
    pub thrown: Vec<Thrown>,
    pub skipped: Option<String>,
    pub output: String,
}

impl Case {
    pub fn outcome(&self) -> Outcome {
        self.outcome.unwrap_or(Outcome::Passed)
    }
}

/// The test cases of a JUnit XML report (`<testsuite>` or
/// `<testsuites>`), in order. Surefire and Gradle write the same shape:
///
/// ```text
/// <testsuite name="demo.CalcTest" tests="3" failures="1" ...>
///   <testcase name="halves" classname="demo.CalcTest" time="0.002">
///     <failure message="..." type="org.opentest4j.AssertionFailedError">stack</failure>
///     <system-out>...</system-out>
///   </testcase>
///   <testcase name="later" classname="demo.CalcTest" time="0"><skipped message="not yet"/></testcase>
/// </testsuite>
/// ```
pub fn xml_cases(document: &str) -> Vec<Case> {
    let mut out: Vec<Case> = Vec::new();
    let mut case: Option<Case> = None;
    // The element whose text is being gathered.
    let mut inside: Option<String> = None;
    let mut text = String::new();
    for token in tokens(document) {
        match token {
            Token::Start {
                ref name,
                ref attrs,
                empty,
            } => {
                let attr = |key: &str| attrs.iter().find(|(k, _)| k == key).map(|(_, v)| v.clone());
                match name.as_str() {
                    "testcase" => {
                        let new = Case {
                            class: attr("classname").unwrap_or_default(),
                            name: attr("name").unwrap_or_default(),
                            time: attr("time")
                                .and_then(|t| t.parse::<f64>().ok())
                                .filter(|t| t.is_finite() && *t >= 0.0)
                                .map(Duration::from_secs_f64),
                            ..Case::default()
                        };
                        if empty {
                            out.push(new);
                        } else {
                            case = Some(new);
                        }
                    }
                    "failure" | "error" | "flakyFailure" | "rerunFailure" => {
                        if let Some(case) = case.as_mut() {
                            let first = name == "failure" || name == "error";
                            if first {
                                case.outcome = Some(Outcome::Failed);
                            }
                            if first || case.thrown.is_empty() {
                                case.thrown.push(Thrown {
                                    message: attr("message").unwrap_or_default(),
                                    kind: attr("type").unwrap_or_default(),
                                    ..Thrown::default()
                                });
                            }
                            if !empty {
                                inside = Some(name.clone());
                                text.clear();
                            }
                        }
                    }
                    "skipped" => {
                        if let Some(case) = case.as_mut() {
                            case.outcome = Some(Outcome::Ignored);
                            case.skipped = Some(attr("message").unwrap_or_default());
                        }
                    }
                    "system-out" | "system-err" if case.is_some() && !empty => {
                        inside = Some(name.clone());
                        text.clear();
                    }
                    _ => {}
                }
            }
            Token::Text(t) => {
                if inside.is_some() {
                    text.push_str(&t);
                }
            }
            Token::End { name } => match name.as_str() {
                "testcase" => out.extend(case.take()),
                "failure" | "error" | "flakyFailure" | "rerunFailure" => {
                    if let (Some(case), Some(_)) = (case.as_mut(), inside.take()) {
                        if let Some(last) = case.thrown.last_mut() {
                            if last.stack.is_empty() {
                                last.stack = std::mem::take(&mut text);
                            }
                        }
                    }
                }
                "system-out" | "system-err" => {
                    if let (Some(case), Some(_)) = (case.as_mut(), inside.take()) {
                        case.output.push_str(&text);
                        text.clear();
                    }
                }
                _ => {}
            },
        }
    }
    out
}

/// The JUnit XML reports in `dir` (`TEST-*.xml`) written at or after
/// `since`, by path.
pub fn reports(dir: &Path, since: std::time::SystemTime) -> Vec<(PathBuf, std::time::SystemTime)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut out: Vec<(PathBuf, std::time::SystemTime)> = entries
        .filter_map(Result::ok)
        .filter_map(|e| {
            let path = e.path();
            let name = path.file_name()?.to_str()?;
            if !(name.starts_with("TEST-") && name.ends_with(".xml")) {
                return None;
            }
            let modified = e.metadata().ok()?.modified().ok()?;
            (modified >= since).then_some((path, modified))
        })
        .collect();
    out.sort();
    out
}

/// A build tool's program's own name: no folder, no `.bat`, `.cmd` or
/// `.exe`.
pub fn program_name(program: &str) -> &str {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    [".bat", ".cmd", ".exe"]
        .iter()
        .find_map(|ext| name.strip_suffix(ext))
        .unwrap_or(name)
}

/// A test's name for a row that runs it alone: `<Class>.<method>`, the
/// class's alone for a test that is its class.
pub fn row_name(full: &str) -> String {
    let (class, name) = split(full);
    match method(name) {
        "" => simple_name(class).to_string(),
        m if class.is_empty() => m.to_string(),
        m => format!("{}.{m}", simple_name(class)),
    }
}

/// A build tool's line as its tool reads it: the tool's name and its own
/// arguments. A wrapper that lost its mode is started through `sh`
/// (`crate::jvm`'s `wrapper_line`: `sh <dir>/gradlew <args>`), and its
/// name and arguments are then the words after `sh`.
pub fn tool_line(command: &crate::config::Command) -> (&str, &[String]) {
    let name = program_name(&command.program);
    match command.args.first() {
        Some(script) if name == "sh" && matches!(program_name(script), "gradlew" | "mvnw") => {
            (program_name(script), &command.args[1..])
        }
        _ => (name, &command.args),
    }
}

/// `command` with its tool's own arguments made by `own` from them (what
/// [`tool_line`] gives), a wrapper started through `sh` kept before them.
pub fn set_tool_args(command: &mut crate::config::Command, own: Vec<String>) {
    let kept = command.args.len() - tool_line(command).1.len();
    command.args.truncate(kept);
    command.args.extend(own);
}

/// `command`'s line for the console, from its program and arguments.
pub fn redisplay(command: &mut crate::config::Command) {
    command.display = std::iter::once(command.program.as_str())
        .chain(command.args.iter().map(|a| a.as_str()))
        .map(|a| {
            if a.is_empty() || a.contains([' ', '|', '&', '$', '*', '(', ')', '\'', '"', '#']) {
                format!("'{}'", a.replace('\'', "'\\''"))
            } else {
                a.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join(" ");
}

/// The folder a file is a test source of a JVM project in: below `root`,
/// under `<project>/src/<set>/<language>/` where the set's name says
/// test (`test`, `integrationTest`, `testFixtures`), with the set's name;
/// the project is the folder holding `src`.
pub fn test_source(path: &Path, root: &Path) -> Option<(PathBuf, String)> {
    let mut at = path.parent()?;
    loop {
        let parent = at.parent()?;
        if parent.file_name().is_some_and(|n| n == "src") {
            let set = at.file_name()?.to_str()?.to_string();
            let project = parent.parent()?;
            if !project.starts_with(root) || !set.to_ascii_lowercase().contains("test") {
                return None;
            }
            return Some((project.to_path_buf(), set));
        }
        if !parent.starts_with(root) {
            return None;
        }
        at = parent;
    }
}

/// A source test's class (its binary name) and, for one test, its
/// method: the titles of its groups joined by `$` after the outermost.
pub fn source_class(titles: &[String], group: bool) -> Option<(String, Option<String>)> {
    let (classes, method) = if group {
        (titles, None)
    } else {
        let (method, classes) = titles.split_last()?;
        (classes, Some(method.clone()))
    };
    let (first, nested) = classes.split_first()?;
    let mut class = first.clone();
    for inner in nested {
        class.push('$');
        class.push_str(inner);
    }
    Some((class, method))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_split_back_and_their_rows_group_nested_classes_and_invocations() {
        let full = full_name("demo.CalcTest$Negative", "halvesDown()");
        assert_eq!(full, "demo.CalcTest$Negative#halvesDown()");
        assert_eq!(split(&full), ("demo.CalcTest$Negative", "halvesDown()"));
        assert_eq!(top_class("demo.CalcTest$Negative"), "demo.CalcTest");
        assert_eq!(simple_name("demo.CalcTest$Negative"), "Negative");
        assert_eq!(simple_name("demo.CalcTest"), "CalcTest");
        assert_eq!(method("positive(int)[2]"), "positive");
        assert_eq!(method("roundTrip[0](1)"), "roundTrip");
        assert_eq!(method("doubles two()"), "doubles two");
        let p = path(&full);
        assert_eq!(
            (p.groups, p.leaf),
            (vec!["Negative".to_string()], "halvesDown()".into())
        );
        let p = path("demo.CalcTest#positive(int)[2]");
        assert_eq!(
            (p.groups, p.leaf),
            (vec!["positive(int)".into()], "[2]".into())
        );
        // TestNG's and JUnit 4's are rows of their own.
        assert_eq!(path("demo.T#roundTrip[0](1)").leaf, "roundTrip[0](1)");
        assert_eq!(path("demo.T$Many#roundTrip[1]").leaf, "roundTrip[1]");

        // A display name a run gave is the row's words.
        let displays = Displays::default();
        displays.learn("demo.CalcTest#positive(int)[2]", "[2] 2");
        displays.learn("demo.CalcTest#strings()", "strings differ");
        displays.learn("demo.CalcTest#doubles()", "doubles()");
        assert_eq!(
            displays.path("demo.CalcTest#positive(int)[2]").leaf,
            "[2] 2"
        );
        assert_eq!(
            displays.path("demo.CalcTest#strings()").leaf,
            "strings differ"
        );
        assert_eq!(displays.path("demo.CalcTest#doubles()").leaf, "doubles()");
        assert!(displays.0.lock().unwrap().len() == 2);
    }

    #[test]
    fn the_frameworks_messages_give_their_two_sides() {
        let c = comparison("half of four ==> expected: <3> but was: <2>").unwrap();
        assert_eq!(
            (c.left.as_str(), c.right.as_str(), c.message.as_deref()),
            ("3", "2", Some("half of four"))
        );
        let c = comparison("expected: <hello world> but was: <hello there>").unwrap();
        assert_eq!(
            (c.left.as_str(), c.right.as_str(), c.message),
            ("hello world", "hello there", None)
        );
        let c = comparison("half of four expected:<3> but was:<2>").unwrap();
        assert_eq!(
            (c.left.as_str(), c.message.as_deref()),
            ("3", Some("half of four"))
        );
        let c = comparison("half of four expected [3] but found [2]").unwrap();
        assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
        assert!(comparison("boom").is_none());
    }

    #[test]
    fn a_frame_names_its_class_file_and_line_whatever_its_loader() {
        assert_eq!(
            frame("\tat app//demo.CalcTest.strings(CalcTest.java:27)"),
            Some(("demo.CalcTest".into(), "CalcTest.java".into(), 27))
        );
        assert_eq!(
            frame("at java.base@21.0.13.1/java.util.ArrayList.forEach(ArrayList.java:1596)"),
            Some(("java.util.ArrayList".into(), "ArrayList.java".into(), 1596))
        );
        assert_eq!(
            frame("\tat demo.CalcTest$Negative.down(CalcTests.kt:14)").map(|f| f.0),
            Some("demo.CalcTest$Negative".into())
        );
        assert!(frame("\tat jdk.internal.Native(Native Method)").is_none());
        assert!(frame("org.opentest4j.AssertionFailedError: x").is_none());
    }

    #[test]
    fn a_line_declaring_a_test_method_gives_its_name() {
        let name = |l: &str| declared_name(l).map(|(n, _)| n);
        assert_eq!(name("    void doubles() {"), Some("doubles".into()));
        assert_eq!(name("    public void one() {}"), Some("one".into()));
        assert_eq!(
            name("    Stream<DynamicTest> many() {"),
            Some("many".into())
        );
        assert_eq!(
            name("    fun `doubles two`() {"),
            Some("doubles two".into())
        );
        assert_eq!(name("    @Test fun halves() = Unit"), Some("halves".into()));
        assert_eq!(name("        assertEquals(4, Calc.twice(2));"), None);
        assert_eq!(name("        return twice(x);"), None);
        assert_eq!(name("        Foo foo = new Foo();"), None);
        assert_eq!(name("    // void old() {"), None);
    }

    #[test]
    fn a_test_source_is_below_a_test_set_of_a_project() {
        let root = Path::new("/w");
        assert_eq!(
            test_source(Path::new("/w/app/src/test/java/demo/A.java"), root),
            Some((PathBuf::from("/w/app"), "test".into()))
        );
        assert_eq!(
            test_source(Path::new("/w/src/integrationTest/kotlin/A.kt"), root),
            Some((PathBuf::from("/w"), "integrationTest".into()))
        );
        assert_eq!(
            test_source(Path::new("/w/src/main/java/A.java"), root),
            None
        );
        assert_eq!(
            test_source(Path::new("/elsewhere/src/test/java/A.java"), root),
            None
        );
        assert_eq!(test_source(Path::new("/w/A.java"), root), None);
    }

    #[test]
    fn a_source_tests_titles_name_its_class_and_method() {
        let t = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        assert_eq!(
            source_class(&t(&["demo.CalcTest", "Negative", "down"]), false),
            Some(("demo.CalcTest$Negative".into(), Some("down".into())))
        );
        assert_eq!(
            source_class(&t(&["demo.CalcTest"]), true),
            Some(("demo.CalcTest".into(), None))
        );
        assert_eq!(source_class(&t(&["x"]), false), None);
    }

    #[test]
    fn junit_xml_gives_each_case_with_its_failure_skip_and_output() {
        let document = r#"<?xml version="1.0" encoding="UTF-8"?>
<testsuite name="demo.CalcTest$Negative" tests="4">
  <properties><property name="a" value="b"/></properties>
  <testcase name="strings" classname="demo.CalcTest" time="0.016">
    <failure message="expected: &lt;hello world&gt; but was: &lt;hello there&gt;" type="org.opentest4j.AssertionFailedError"><![CDATA[org.opentest4j.AssertionFailedError: expected: <hello world> but was: <hello there>
	at demo.CalcTest.strings(CalcTest.java:27)
]]></failure>
  </testcase>
  <testcase name="throwsOne" classname="demo.CalcTest" time="0.002">
    <error message="boom" type="java.lang.IllegalStateException">java.lang.IllegalStateException: boom</error>
  </testcase>
  <testcase name="later" classname="demo.CalcTest" time="0.0">
    <skipped message="not yet"/>
  </testcase>
  <testcase name="doubles" classname="demo.CalcTest" time="0.001">
    <system-out><![CDATA[doubling 2
]]></system-out>
  </testcase>
  <testcase name="halvesDown" classname="demo.CalcTest$Negative" time="0.001"/>
</testsuite>"#;
        let cases = xml_cases(document);
        assert_eq!(cases.len(), 5);
        assert_eq!(cases[0].outcome(), Outcome::Failed);
        assert_eq!(
            cases[0].thrown[0].kind,
            "org.opentest4j.AssertionFailedError"
        );
        assert!(cases[0].thrown[0].stack.contains("CalcTest.java:27"));
        assert_eq!(cases[1].thrown[0].message, "boom");
        assert_eq!(cases[2].outcome(), Outcome::Ignored);
        assert_eq!(cases[2].skipped.as_deref(), Some("not yet"));
        assert_eq!(cases[3].output, "doubling 2\n");
        assert_eq!(cases[3].outcome(), Outcome::Passed);
        assert_eq!(cases[4].class, "demo.CalcTest$Negative");
        assert_eq!(cases[0].time, Some(Duration::from_millis(16)));
    }

    #[test]
    fn a_failure_is_placed_in_the_tests_own_source() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("src/test/kotlin/demo/CalcTests.kt");
        std::fs::create_dir_all(file.parent().unwrap()).unwrap();
        std::fs::write(
            &file,
            "package demo\n\nclass CalcTest {\n    @Test\n    fun `doubles two`() {\n    }\n}\n",
        )
        .unwrap();
        let thrown = Thrown {
            message: "expected: <3> but was: <2>".into(),
            kind: "org.opentest4j.AssertionFailedError".into(),
            stack: "org.opentest4j.AssertionFailedError: expected: <3> but was: <2>\n\
                    \tat org.junit.jupiter.api.Assertions.assertEquals(Assertions.java:531)\n\
                    \tat demo.CalcTest.halves(CalcTests.kt:5)\n"
                .into(),
            expected: None,
            actual: None,
        };
        let f = failure(&[thrown], "demo.CalcTest", Some(dir.path())).unwrap();
        let at = f.location.unwrap();
        assert_eq!((Path::new(&at.path), at.line), (file.as_path(), 5));
        assert_eq!(f.comparison.unwrap().left, "3");
        // A test's place, in a Kotlin file not named after its class.
        let mut sources = Sources::default();
        let at = sources
            .place(dir.path(), "demo.CalcTest", "doubles two()")
            .unwrap();
        assert_eq!((at.line, at.column), (5, 9));
        // Not an assertion: its class says what it is.
        let thrown = Thrown {
            message: "boom".into(),
            kind: "java.lang.IllegalStateException".into(),
            ..Thrown::default()
        };
        assert_eq!(
            failure(&[thrown], "demo.CalcTest", None).unwrap().message,
            "java.lang.IllegalStateException: boom"
        );
    }

    /// A build in a workspace opened through a link: the folders the tool
    /// names by their real paths are the workspace's own.
    #[cfg(unix)]
    #[test]
    fn a_projects_folder_is_spelled_as_the_workspace_is() {
        let dir = tempfile::tempdir().unwrap();
        let base = dir.path().canonicalize().unwrap();
        std::fs::create_dir_all(base.join("real/shop/app")).unwrap();
        std::fs::create_dir_all(base.join("real/shop/lib")).unwrap();
        std::os::unix::fs::symlink(base.join("real"), base.join("link")).unwrap();
        let (shop, real) = (base.join("link/shop"), base.join("real/shop"));
        assert_eq!(spelled(&real, &shop), shop);
        assert_eq!(spelled(&real.join("app"), &shop), shop.join("app"));
        // A sibling of the folder the tool ran in, and the build's root.
        assert_eq!(
            spelled(&real.join("lib"), &shop.join("app")),
            shop.join("lib")
        );
        assert_eq!(spelled(&real, &shop.join("app")), shop);
        // With no link, and for a folder that is not there, as it was.
        assert_eq!(spelled(&real.join("app"), &real), real.join("app"));
        assert_eq!(
            spelled(Path::new("/no/w"), Path::new("/no/w")),
            Path::new("/no/w")
        );
    }
}
