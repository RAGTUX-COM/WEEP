//! CTest (CMake 3.21 and later for the JUnit file; the forms are 4.1's):
//! the arguments of a run, a listing and a rerun, and the readers of
//! their output.
//!
//! A run prints a line as each test starts and one as it ends:
//!
//! ```text
//! Test project /w/build
//!     Start  1: unit
//! 1/3 Test  #1: unit .............................   Passed    0.01 sec
//!     Start  2: fails
//! 2/3 Test  #2: fails ............................***Failed    0.01 sec
//! 3/3 Test  #3: off ..............................***Not Run (Disabled)   0.00 sec
//! Total Test time (real) =   0.03 sec
//! ```
//!
//! With `-V` each line of a test's output comes as `<number>: <line>`.
//! Otherwise the tests' output is in the JUnit file (`--output-junit`),
//! read at the end. A listing is `ctest --show-only=json-v1`: each test's
//! command, properties and the `add_test` that declared it.

use super::super::event::{Outcome, Stream, Suite, Summary, TestEvent};
use super::super::failure::Location;
use super::xml::{tokens, Token};
use serde_json::Value;
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::time::Duration;

/// Options that make a run something the Tests tool does not follow:
/// they list, or print no result lines.
pub const NOT_FOLLOWED: [&str; 6] = ["-N", "--show-only", "--help", "--version", "-Q", "--quiet"];

/// Options whose value is the next argument, among those WEEP replaces.
fn with_value(arg: &str) -> bool {
    matches!(
        arg,
        "--output-junit" | "-R" | "--tests-regex" | "-O" | "--output-log"
    )
}

/// `args` without the options `names` and their values.
fn without(args: &[String], names: &[&str]) -> Vec<String> {
    let mut out = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if names.contains(&arg.as_str()) {
            if with_value(arg) {
                it.next();
            }
            continue;
        }
        if names.iter().any(|n| arg.starts_with(&format!("{n}="))) {
            continue;
        }
        out.push(arg.clone());
    }
    out
}

/// The arguments of a run whose results WEEP reads: the user's, with the
/// JUnit file written to `junit` where given, and none of the forms that
/// change CTest's result lines (`--progress`).
pub fn run_args(user: &[String], junit: Option<&Path>) -> Vec<String> {
    let mut args = without(user, &["--output-junit", "--progress"]);
    if let Some(file) = junit {
        args.push("--output-junit".into());
        args.push(file.display().to_string());
    }
    args
}

/// `user` narrowed to exactly the tests `names`.
pub fn filtered(user: &[String], names: &[&str]) -> Vec<String> {
    let mut args = without(user, &["-R", "--tests-regex", "--rerun-failed"]);
    args.push("-R".into());
    args.push(regex_of(names));
    args
}

/// An anchored regular expression (CMake's) matching exactly `names`.
pub fn regex_of(names: &[&str]) -> String {
    let each: Vec<String> = names.iter().map(|n| escape(n)).collect();
    match each.as_slice() {
        [one] => format!("^{one}$"),
        many => format!("^({})$", many.join("|")),
    }
}

/// `text` with every character CMake's regular expressions read escaped.
pub fn escape(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        if "\\^$.[]*+?()|".contains(c) {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The arguments of a listing of the tests `user` selects in `build`.
pub fn list_args(user: &[String], build: &Path, config: Option<&str>) -> Vec<String> {
    let mut args = vec![
        "--show-only=json-v1".to_string(),
        "--test-dir".into(),
        build.display().to_string(),
    ];
    if let Some(c) = config {
        args.extend(["-C".into(), c.to_string()]);
    }
    // The user's selection, nothing that changes the output.
    let mut it = user.iter();
    while let Some(arg) = it.next() {
        let selects = [
            "-R",
            "--tests-regex",
            "-E",
            "--exclude-regex",
            "-L",
            "--label-regex",
            "-LE",
            "--label-exclude",
            "-C",
            "--build-config",
        ];
        if selects.contains(&arg.as_str())
            && !(config.is_some() && (arg == "-C" || arg == "--build-config"))
        {
            args.push(arg.clone());
            args.extend(it.next().cloned());
        }
    }
    args
}

/// A result line's status (after the name and its dots, before the time)
/// as an outcome and a note.
fn status(text: &str) -> (Outcome, Option<String>) {
    let text = text.trim().trim_start_matches('*').trim();
    if text.starts_with("Passed") {
        return (Outcome::Passed, None);
    }
    if text.starts_with("Skipped") || text.starts_with("Not Run (Disabled)") {
        let why = text.strip_prefix("Not Run ").unwrap_or(text);
        let why = why.trim_matches(|c| c == '(' || c == ')');
        return (Outcome::Ignored, Some(why.to_string()));
    }
    (Outcome::Failed, Some(text.to_string()))
}

/// `1/3 Test  #1: unit .....   Passed    0.01 sec` as the test's number
/// and what follows its colon.
fn result_line(line: &str) -> Option<(usize, &str)> {
    let line = line.trim_start();
    let (count, rest) = line.split_once(' ')?;
    let (a, b) = count.split_once('/')?;
    if !(a.chars().all(|c| c.is_ascii_digit()) && b.chars().all(|c| c.is_ascii_digit())) {
        return None;
    }
    let rest = rest.strip_prefix("Test")?.trim_start().strip_prefix('#')?;
    let (number, rest) = rest.split_once(": ")?;
    Some((number.trim().parse().ok()?, rest))
}

/// What follows a result line's colon, given the test's name when known:
/// the name, the status and the time.
fn result_parts(rest: &str, known: Option<&str>) -> (String, String, Option<Duration>) {
    let rest = rest.trim_end();
    let (body, time) = match rest.strip_suffix(" sec") {
        Some(body) => match body.trim_end().rsplit_once(' ') {
            Some((head, t)) => (head, t.parse::<f64>().ok().map(Duration::from_secs_f64)),
            None => (body, None),
        },
        None => (rest, None),
    };
    let (name, after) = match known.and_then(|n| body.strip_prefix(n).map(|after| (n, after))) {
        Some((name, after)) => (name.to_string(), after),
        None => {
            // The dots, or `***` right after the name.
            let end = [body.find(" ."), body.find("***"), body.find("   ")]
                .into_iter()
                .flatten()
                .min()
                .unwrap_or(body.len());
            (body[..end].trim().to_string(), &body[end..])
        }
    };
    let status = after.trim_start_matches([' ', '.']).to_string();
    (name, status, time)
}

/// The suite of a CTest run or listing for the project in `source`.
pub fn suite(source: &Path) -> Suite {
    let label = source
        .file_name()
        .map(|n| n.to_string_lossy().into_owned())
        .unwrap_or_else(|| source.display().to_string());
    Suite {
        above: Vec::new(),
        name: source.display().to_string(),
        kind: "ctest".into(),
        label,
        dir: Some(source.to_path_buf()),
    }
}

/// Reads a CTest run.
#[derive(Debug)]
pub struct CtestReader {
    suite: Suite,
    announced: bool,
    junit: Option<PathBuf>,
    /// Test numbers to names, from the `Start` lines.
    names: HashMap<usize, String>,
    finished: HashSet<String>,
    /// Tests that had output lines (`-V`): the JUnit file's is not added.
    said: HashSet<String>,
    summary: Summary,
    ended: bool,
    /// CTest refused an argument (an old one, `--output-junit`).
    refused: bool,
}

impl CtestReader {
    pub fn new(suite: Suite, junit: Option<PathBuf>) -> CtestReader {
        CtestReader {
            suite,
            announced: false,
            junit,
            names: HashMap::new(),
            finished: HashSet::new(),
            said: HashSet::new(),
            summary: Summary::default(),
            ended: false,
            refused: false,
        }
    }

    fn finished(
        &mut self,
        name: String,
        outcome: Outcome,
        duration: Option<Duration>,
        output: Option<String>,
        message: Option<String>,
    ) -> TestEvent {
        match outcome {
            Outcome::Passed => self.summary.passed += 1,
            Outcome::Failed => self.summary.failed += 1,
            Outcome::Ignored => self.summary.ignored += 1,
        }
        self.finished.insert(name.clone());
        TestEvent::Finished {
            suite: 0,
            name,
            outcome,
            duration,
            output,
            message,
        }
    }

    fn line(&mut self, stream: Stream, line: &str) -> Option<TestEvent> {
        let trimmed = line.trim_start();
        if stream == Stream::Stderr {
            if line.contains("Unknown argument") {
                self.refused = true;
            }
            return None;
        }
        if trimmed.starts_with("Test project ") {
            return Some(TestEvent::SuiteStarted {
                suite: 0,
                test_count: 0,
            });
        }
        if let Some(rest) = trimmed.strip_prefix("Start ") {
            let (number, name) = rest.split_once(": ")?;
            let number: usize = number.trim().parse().ok()?;
            let name = name.trim_end().to_string();
            self.names.insert(number, name.clone());
            return Some(TestEvent::Started { suite: 0, name });
        }
        if let Some((number, rest)) = result_line(line) {
            let known = self.names.get(&number).cloned();
            let (name, status_text, time) = result_parts(rest, known.as_deref());
            let (outcome, message) = status(&status_text);
            self.names.entry(number).or_insert_with(|| name.clone());
            return Some(self.finished(name, outcome, time, None, message));
        }
        if let Some(rest) = trimmed.strip_prefix("Total Test time (real) =") {
            self.summary.duration = rest
                .trim()
                .strip_suffix(" sec")
                .and_then(|t| t.trim().parse::<f64>().ok())
                .map(Duration::from_secs_f64);
            self.ended = true;
            return Some(TestEvent::SuiteFinished {
                suite: 0,
                summary: self.summary.clone(),
                listed: false,
            });
        }
        // `-V`: `<number>: <line>`.
        let (number, text) = line.split_once(": ")?;
        let name = self.names.get(&number.parse::<usize>().ok()?)?.clone();
        self.said.insert(name.clone());
        Some(TestEvent::Output {
            suite: 0,
            name,
            text: format!("{text}\n"),
        })
    }

    /// The JUnit file's events: each test's output, and the results the
    /// text did not give.
    fn junit_events(&mut self, out: &mut Vec<TestEvent>) {
        let Some(path) = self.junit.clone() else {
            return;
        };
        let Ok(text) = std::fs::read_to_string(&path) else {
            return;
        };
        let _ = std::fs::remove_file(&path);
        for case in junit_cases(&text) {
            if self.finished.contains(&case.name) {
                if !self.said.contains(&case.name) && !case.output.is_empty() {
                    out.push(TestEvent::Output {
                        suite: 0,
                        name: case.name,
                        text: case.output,
                    });
                }
                continue;
            }
            let finished = self.finished(
                case.name,
                case.outcome,
                case.time,
                Some(case.output),
                case.message,
            );
            out.push(finished);
        }
    }
}

/// One `<testcase>` of CTest's JUnit file.
#[derive(Clone, Debug, PartialEq)]
pub struct JunitCase {
    pub name: String,
    pub outcome: Outcome,
    pub time: Option<Duration>,
    pub message: Option<String>,
    pub output: String,
}

/// The test cases of a JUnit file as CTest writes it (`status` of `run`,
/// `fail`, `notrun` or `disabled`; a `<failure>` or `<skipped>` with its
/// message; `<system-out>`).
pub fn junit_cases(text: &str) -> Vec<JunitCase> {
    let mut out: Vec<JunitCase> = Vec::new();
    let mut in_output = false;
    for token in tokens(text) {
        match &token {
            Token::Start { name, .. } if name == "testcase" => {
                let status = token.attr("status").unwrap_or("run");
                out.push(JunitCase {
                    name: token.attr("name").unwrap_or_default().to_string(),
                    outcome: match status {
                        "fail" => Outcome::Failed,
                        "notrun" | "disabled" => Outcome::Ignored,
                        _ => Outcome::Passed,
                    },
                    time: token
                        .attr("time")
                        .and_then(|t| t.parse::<f64>().ok())
                        .filter(|t| t.is_finite() && *t >= 0.0)
                        .map(Duration::from_secs_f64),
                    message: (status == "disabled").then(|| "Disabled".to_string()),
                    output: String::new(),
                });
            }
            Token::Start { name, .. } if name == "failure" || name == "skipped" => {
                if let Some(case) = out.last_mut() {
                    if name == "failure" {
                        case.outcome = Outcome::Failed;
                    }
                    case.message = token.attr("message").map(str::to_string);
                }
            }
            Token::Start { name, empty, .. } if name == "system-out" => in_output = !empty,
            Token::End { name } if name == "system-out" => in_output = false,
            Token::Text(text) if in_output => {
                if let Some(case) = out.last_mut() {
                    case.output.push_str(text);
                }
            }
            _ => {}
        }
    }
    out
}

impl super::super::Reader for CtestReader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        if !std::mem::replace(&mut self.announced, true) {
            out.push(TestEvent::Suite {
                suite: 0,
                info: self.suite.clone(),
            });
        }
        match self.line(stream, line) {
            Some(event) => out.push(event),
            None => out.push(TestEvent::Text {
                stream,
                line: line.to_string(),
            }),
        }
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        if !std::mem::replace(&mut self.announced, true) {
            out.push(TestEvent::Suite {
                suite: 0,
                info: self.suite.clone(),
            });
        }
        self.junit_events(&mut out);
        if self.refused && self.finished.is_empty() {
            out.push(TestEvent::Unreadable);
        } else if !self.ended && !self.finished.is_empty() {
            out.push(TestEvent::SuiteFinished {
                suite: 0,
                summary: self.summary.clone(),
                listed: false,
            });
        }
        out
    }
}

/// One test of a `--show-only=json-v1` listing.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Listed {
    pub name: String,
    pub command: Vec<String>,
    pub working_dir: Option<String>,
    pub environment: Vec<(String, String)>,
    pub disabled: bool,
    /// The program's own test it runs, where that is known
    /// (`weep_cmake::discovered`): `Nums/P.Even/1` of `d.Nums/P.Even/3`.
    pub own: Option<String>,
    /// Where that one stands in the source, else the `add_test` that
    /// declared this one.
    pub location: Option<Location>,
}

/// The place of the program's own test a listed one runs.
fn own_place(test: &Value) -> Option<Location> {
    let own = test.get("weep")?;
    Some(Location {
        path: own.get("file")?.as_str()?.to_string(),
        line: own.get("line")?.as_u64()? as u32,
        column: 1,
    })
}

/// The tests of a `--show-only=json-v1` listing.
pub fn listing(json: &Value) -> Vec<Listed> {
    let graph = json.get("backtraceGraph");
    let place = |node: u64| -> Option<Location> {
        let graph = graph?;
        let node = graph.get("nodes")?.get(node as usize)?;
        let file = graph
            .get("files")?
            .get(node.get("file")?.as_u64()? as usize)?
            .as_str()?;
        Some(Location {
            path: file.to_string(),
            line: node.get("line")?.as_u64()? as u32,
            column: 1,
        })
    };
    let mut out = Vec::new();
    for test in json
        .get("tests")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let property = |key: &str| {
            test.get("properties")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .find(|p| p.get("name").and_then(Value::as_str) == Some(key))
                .and_then(|p| p.get("value"))
        };
        let environment = property("ENVIRONMENT")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (k.to_string(), v.to_string()))
            .collect();
        out.push(Listed {
            name: test
                .get("name")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string(),
            command: test
                .get("command")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(Value::as_str)
                .map(str::to_string)
                .collect(),
            working_dir: property("WORKING_DIRECTORY")
                .and_then(Value::as_str)
                .map(str::to_string),
            environment,
            disabled: property("DISABLED").and_then(Value::as_bool) == Some(true),
            own: test
                .pointer("/weep/name")
                .and_then(Value::as_str)
                .map(str::to_string),
            location: own_place(test).or_else(|| {
                test.get("backtrace")
                    .and_then(Value::as_u64)
                    .and_then(place)
            }),
        });
    }
    out
}

/// Reads a `--show-only=json-v1` listing: the JSON whole at the end.
#[derive(Debug)]
pub struct ListReader {
    suite: Suite,
    json: String,
}

impl ListReader {
    pub fn new(suite: Suite) -> ListReader {
        ListReader {
            suite,
            json: String::new(),
        }
    }
}

impl super::super::Reader for ListReader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        if stream == Stream::Stdout {
            self.json.push_str(line);
            self.json.push('\n');
            return Vec::new();
        }
        vec![TestEvent::Text {
            stream,
            line: line.to_string(),
        }]
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let Ok(json) = serde_json::from_str::<Value>(&self.json) else {
            return vec![TestEvent::Text {
                stream: Stream::Stdout,
                line: self.json.trim_end().to_string(),
            }];
        };
        let mut out = vec![TestEvent::Suite {
            suite: 0,
            info: self.suite.clone(),
        }];
        for test in listing(&json) {
            out.push(TestEvent::Discovered {
                suite: 0,
                name: test.name,
                ignored: test.disabled,
                message: None,
                location: test.location,
            });
        }
        out.push(TestEvent::SuiteFinished {
            suite: 0,
            summary: Summary::default(),
            listed: true,
        });
        out
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::testing::Reader;

    fn strings(words: &[&str]) -> Vec<String> {
        words.iter().map(|w| w.to_string()).collect()
    }

    #[test]
    fn the_arguments_of_a_run_a_listing_and_a_rerun() {
        let user = strings(&[
            "-R",
            "^unit",
            "--output-junit",
            "old.xml",
            "--progress",
            "-j",
            "4",
            "-L",
            "fast",
        ]);
        assert_eq!(
            run_args(&user, Some(Path::new("/c/j.xml"))),
            [
                "-R",
                "^unit",
                "-j",
                "4",
                "-L",
                "fast",
                "--output-junit",
                "/c/j.xml"
            ]
        );
        assert_eq!(
            run_args(&user, None),
            ["-R", "^unit", "-j", "4", "-L", "fast"]
        );
        assert_eq!(
            filtered(
                &strings(&["-R", "^unit", "--rerun-failed", "-j", "4"]),
                &["a.b", "c(1)"]
            ),
            ["-j", "4", "-R", r"^(a\.b|c\(1\))$"]
        );
        assert_eq!(regex_of(&["x+y"]), r"^x\+y$");
        assert_eq!(
            list_args(&user, Path::new("/w/b"), Some("Debug")),
            [
                "--show-only=json-v1",
                "--test-dir",
                "/w/b",
                "-C",
                "Debug",
                "-R",
                "^unit",
                "-L",
                "fast"
            ]
        );
    }

    #[test]
    fn result_lines_read_with_and_without_their_start() {
        assert_eq!(
            result_line("2/7 Test  #2: d.Math.Subs ......................***Failed    0.00 sec"),
            Some((2, "d.Math.Subs ......................***Failed    0.00 sec"))
        );
        assert_eq!(result_line("Test project /w/b"), None);
        let cases = [
            (
                "unit .....   Passed    0.01 sec",
                Some("unit"),
                ("unit", Outcome::Passed, None),
            ),
            (
                "unit .....   Passed    0.01 sec",
                None,
                ("unit", Outcome::Passed, None),
            ),
            (
                "a.b ...***Failed  Required regular expression not found. Regex=[x]  0.01 sec",
                None,
                (
                    "a.b",
                    Outcome::Failed,
                    Some("Failed  Required regular expression not found. Regex=[x]"),
                ),
            ),
            (
                "skipme ....***Not Run (Disabled)   0.00 sec",
                Some("skipme"),
                ("skipme", Outcome::Ignored, Some("Disabled")),
            ),
            (
                "s .....***Skipped   0.00 sec",
                None,
                ("s", Outcome::Ignored, Some("Skipped")),
            ),
            (
                "segv ....***Exception: SegFault  0.01 sec",
                Some("segv"),
                ("segv", Outcome::Failed, Some("Exception: SegFault")),
            ),
            (
                "slow ....***Timeout   1.50 sec",
                None,
                ("slow", Outcome::Failed, Some("Timeout")),
            ),
            (
                "gone ....***Not Run   0.00 sec",
                None,
                ("gone", Outcome::Failed, Some("Not Run")),
            ),
        ];
        for (rest, known, (name, outcome, message)) in cases {
            let (n, s, _) = result_parts(rest, known);
            let (o, m) = status(&s);
            assert_eq!(
                (n.as_str(), o, m.as_deref()),
                (name, outcome, message),
                "{rest}"
            );
        }
    }

    #[test]
    fn a_run_reads_live_and_the_junit_file_brings_output() {
        let dir = tempfile::tempdir().unwrap();
        let junit = dir.path().join("j.xml");
        std::fs::write(
            &junit,
            "<?xml version=\"1.0\"?>\n<testsuite>\n<testcase name=\"unit\" time=\"0.01\" status=\"run\">\
             <system-out>hello &amp; bye\n</system-out></testcase>\n<testcase name=\"lost\" status=\"fail\">\
             <failure message=\"Failed\"/><system-out>x\n</system-out></testcase>\n\
             <testcase name=\"off\" time=\"0\" status=\"disabled\"><system-out/></testcase></testsuite>",
        )
        .unwrap();
        let mut reader = CtestReader::new(suite(Path::new("/w")), Some(junit.clone()));
        let mut events = Vec::new();
        for line in
            "Test project /w/build\n    Start 1: unit\n1/2 Test #1: unit ...   Passed    0.01 sec\n\
                     Total Test time (real) =   0.03 sec"
                .lines()
        {
            events.extend(reader.feed(Stream::Stdout, line));
        }
        events.extend(reader.finish());
        assert!(!junit.exists());
        assert!(events.contains(&TestEvent::Output {
            suite: 0,
            name: "unit".into(),
            text: "hello & bye\n".into()
        }));
        assert!(events.iter().any(|e| matches!(
            e,
            TestEvent::Finished { name, outcome: Outcome::Failed, output: Some(o), .. } if name == "lost" && o == "x\n"
        )));
        assert!(events.iter().any(|e| matches!(
            e,
            TestEvent::Finished { name, outcome: Outcome::Ignored, message: Some(m), .. } if name == "off" && m == "Disabled"
        )));
        // `-V`'s numbered lines are the test's output.
        let mut reader = CtestReader::new(suite(Path::new("/w")), None);
        reader.feed(Stream::Stdout, "    Start 3: unit");
        assert_eq!(
            reader.feed(Stream::Stdout, "3: [ RUN      ] Math.Adds"),
            vec![TestEvent::Output {
                suite: 0,
                name: "unit".into(),
                text: "[ RUN      ] Math.Adds\n".into()
            }]
        );
        // An old CTest refusing the JUnit option: the run is unreadable.
        let mut reader =
            CtestReader::new(suite(Path::new("/w")), Some(dir.path().join("none.xml")));
        reader.feed(
            Stream::Stderr,
            "CMake Error: Unknown argument: --output-junit",
        );
        assert!(reader.finish().contains(&TestEvent::Unreadable));
    }

    #[test]
    fn a_listing_gives_each_tests_command_folder_and_place() {
        let json: Value = serde_json::from_str(
            r#"{"backtraceGraph":{"commands":["add_test"],"files":["/w/CMakeLists.txt"],
                "nodes":[{"file":0},{"command":0,"file":0,"line":13,"parent":0}]},
               "kind":"ctestInfo","tests":[
                {"backtrace":1,"command":["/w/b/gt","--gtest_filter=Math.Adds"],"name":"passes",
                 "properties":[{"name":"WORKING_DIRECTORY","value":"/w"},{"name":"ENVIRONMENT","value":["A=1","B=x=y"]}]},
                {"name":"off","command":["/w/b/gt"],"properties":[{"name":"DISABLED","value":true}]}],
               "version":{"major":1,"minor":0}}"#,
        )
        .unwrap();
        let tests = listing(&json);
        assert_eq!(tests.len(), 2);
        assert_eq!(tests[0].command, ["/w/b/gt", "--gtest_filter=Math.Adds"]);
        assert_eq!(tests[0].working_dir.as_deref(), Some("/w"));
        assert_eq!(
            tests[0].environment,
            [
                ("A".to_string(), "1".to_string()),
                ("B".into(), "x=y".into())
            ]
        );
        assert_eq!(tests[0].location.as_ref().unwrap().line, 13);
        assert!(tests[1].disabled && tests[1].location.is_none());
        let mut reader = ListReader::new(suite(Path::new("/w")));
        for line in serde_json::to_string_pretty(&json).unwrap().lines() {
            assert!(reader.feed(Stream::Stdout, line).is_empty());
        }
        let events = reader.finish();
        assert!(events.iter().any(
            |e| matches!(e, TestEvent::Discovered { name, ignored: true, .. } if name == "off")
        ));
        assert!(matches!(
            events.last(),
            Some(TestEvent::SuiteFinished { listed: true, .. })
        ));
    }
}
