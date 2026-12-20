//! GoogleTest's binaries (1.10 and later; the forms are 1.17's): the
//! arguments of a run, a listing and a rerun, and the reader of their
//! output.
//!
//! A run prints its progress as text on standard output and writes its
//! JSON report (`--gtest_output=json:<file>`) when it ends:
//!
//! ```text
//! [==========] Running 10 tests from 5 test suites.
//! [ RUN      ] Math.Adds
//! hello from adds                          (the test's own output)
//! [       OK ] Math.Adds (0 ms)
//! [ RUN      ] Nums/P.Even/1
//! /w/unit.cpp:14: Failure
//! ...
//! [  FAILED  ] Nums/P.Even/1, where GetParam() = 3 (0 ms)
//! [ DISABLED ] Math.DISABLED_Off
//! [==========] 10 tests from 5 test suites ran. (2 ms total)
//! [  FAILED  ] Math.Subs                   (the summary: not a result)
//! ```
//!
//! The text gives the results as they come; the report, read at the end,
//! gives each test's file and line and its failures' places and messages.
//! A listing (`--gtest_list_tests`) prints `Suite.` lines with the tests
//! under them indented, and with `--gtest_output=json:` writes their
//! places too.

use super::super::event::{Outcome, Stream, Suite, Summary, TestEvent};
use super::super::failure::Location;
use super::failures::gtest_report_failure;
use serde_json::Value;
use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::time::Duration;

/// What every GoogleTest flag starts with.
pub const PREFIX: &str = "--gtest_";

/// Flags that make a run something the Tests tool does not follow: it
/// lists, or prints its help.
pub const NOT_FOLLOWED: [&str; 4] = ["--gtest_list_tests", "--help", "-h", "-?"];

/// `args` without the flags `names` (`--gtest_output` and
/// `--gtest_output=...` alike).
fn without(args: &[String], names: &[&str]) -> Vec<String> {
    args.iter()
        .filter(|a| {
            !names
                .iter()
                .any(|n| a.as_str() == *n || a.starts_with(&format!("{n}=")))
        })
        .cloned()
        .collect()
}

/// The arguments of a run whose results WEEP reads: the user's, with the
/// JSON report written to `report`, no colour and no brief form.
pub fn run_args(user: &[String], report: &Path) -> Vec<String> {
    let mut args = without(user, &["--gtest_output", "--gtest_color", "--gtest_brief"]);
    args.push(format!("--gtest_output=json:{}", report.display()));
    args.push("--gtest_color=no".into());
    args
}

/// The arguments of a listing of the tests `user` selects, their places
/// written to `report`.
pub fn list_args(user: &[String], report: &Path) -> Vec<String> {
    let mut args: Vec<String> = user
        .iter()
        .filter(|a| a.starts_with("--gtest_filter") || a.starts_with("--gtest_also_run_disabled"))
        .cloned()
        .collect();
    args.push("--gtest_list_tests".into());
    args.push(format!("--gtest_output=json:{}", report.display()));
    args
}

/// `user` with its filter replaced by `filter`.
pub fn filtered(user: &[String], filter: &str) -> Vec<String> {
    let mut args = without(user, &["--gtest_filter"]);
    args.push(format!("--gtest_filter={filter}"));
    args
}

/// The filter that runs exactly the tests `names` (full names, `Suite.Name`).
pub fn filter_of(names: &[&str]) -> String {
    names.join(":")
}

/// The filter of a group of tests: every test of the suite `suite`,
/// whether plain, parameterised (`Inst/Suite.Name/0`) or typed
/// (`Suite/0.Name`, `Inst/Suite/0.Name`).
pub fn group_filter(suite: &str) -> String {
    format!("{suite}.*:*/{suite}.*:{suite}/*:*/{suite}/*")
}

/// A pattern of `weep_syntax`'s test calls (an escaped regular expression
/// with `.*` for what the run fills in) as a GoogleTest filter, whose `*`
/// is any text.
pub fn glob(pattern: &str) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => out.extend(chars.next()),
            '.' if chars.peek() == Some(&'*') => {
                chars.next();
                out.push('*');
            }
            '.' => out.push('?'),
            c => out.push(c),
        }
    }
    out
}

/// Whether `name` reads as GoogleTest's `Suite.Name` (with `/` parts of a
/// parameterised or typed test).
pub fn is_full_name(name: &str) -> bool {
    let Some((suite, test)) = name.split_once('.') else {
        return false;
    };
    let word = |s: &str| {
        !s.is_empty()
            && s.chars()
                .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '/')
    };
    word(suite) && word(test)
}

/// A result line's name: `Suite.Name, where GetParam() = 3 (0 ms)` as
/// `Suite.Name` and its time.
fn result_of(rest: &str) -> (String, Option<Duration>) {
    let rest = rest.trim();
    let (head, time) = match rest.rsplit_once(" (") {
        Some((head, tail)) if tail.ends_with(" ms)") => (
            head,
            tail.trim_end_matches(" ms)")
                .parse()
                .ok()
                .map(Duration::from_millis),
        ),
        _ => (rest, None),
    };
    let name = head.split(", where ").next().unwrap_or(head);
    (name.trim().to_string(), time)
}

const RUN: &str = "[ RUN      ] ";
const OK: &str = "[       OK ] ";
const FAILED: &str = "[  FAILED  ] ";
const SKIPPED: &str = "[  SKIPPED ] ";
const DISABLED: &str = "[ DISABLED ] ";

/// Reads a run of a GoogleTest binary, or its listing.
#[derive(Debug)]
pub struct GtestReader {
    suite: Suite,
    announced: bool,
    listing: bool,
    /// The JSON report, read and removed at the end.
    report: Option<PathBuf>,
    /// The test that runs.
    current: Option<String>,
    /// Its output, for the reason a skip gives.
    output: String,
    finished: HashSet<String>,
    /// A listing's suite (`Math.`).
    list_suite: Option<String>,
    summary: Summary,
    ended: bool,
}

impl GtestReader {
    pub fn new(suite: Suite, report: Option<PathBuf>, listing: bool) -> GtestReader {
        GtestReader {
            suite,
            announced: false,
            listing,
            report,
            current: None,
            output: String::new(),
            finished: HashSet::new(),
            list_suite: None,
            summary: Summary::default(),
            ended: false,
        }
    }

    fn announce(&mut self, out: &mut Vec<TestEvent>) {
        if !std::mem::replace(&mut self.announced, true) {
            out.push(TestEvent::Suite {
                suite: 0,
                info: self.suite.clone(),
            });
        }
    }

    fn finished(
        &mut self,
        name: String,
        outcome: Outcome,
        duration: Option<Duration>,
        message: Option<String>,
    ) -> TestEvent {
        match outcome {
            Outcome::Passed => self.summary.passed += 1,
            Outcome::Failed => self.summary.failed += 1,
            Outcome::Ignored => self.summary.ignored += 1,
        }
        self.finished.insert(name.clone());
        self.current = None;
        TestEvent::Finished {
            suite: 0,
            name,
            outcome,
            duration,
            output: None,
            message,
        }
    }

    fn list_line(&mut self, line: &str, out: &mut Vec<TestEvent>) -> bool {
        // `Suite.` (maybe `  # TypeParam = int` after it), then `  Name`.
        let text = line.split("  #").next().unwrap_or(line).trim_end();
        if let Some(name) = text.strip_prefix("  ") {
            let Some(suite) = &self.list_suite else {
                return false;
            };
            out.push(TestEvent::Discovered {
                suite: 0,
                name: format!("{suite}{}", name.trim()),
                ignored: name.contains("DISABLED_") || suite.contains("DISABLED_"),
                message: None,
                location: None,
            });
            return true;
        }
        if text.ends_with('.') && !text.contains(' ') {
            self.list_suite = Some(text.to_string());
            return true;
        }
        false
    }

    fn run_line(&mut self, stream: Stream, line: &str, out: &mut Vec<TestEvent>) {
        // A test's output without a newline at its end runs into the next
        // marker.
        let marker = [RUN, OK, FAILED, SKIPPED, DISABLED]
            .iter()
            .filter_map(|m| line.find(m).map(|at| (at, *m)))
            .min();
        let Some((at, marker)) = marker.filter(|_| stream == Stream::Stdout) else {
            match &self.current {
                Some(name) => {
                    self.output.push_str(line);
                    self.output.push('\n');
                    out.push(TestEvent::Output {
                        suite: 0,
                        name: name.clone(),
                        text: format!("{line}\n"),
                    });
                }
                None => self.text(stream, line, out),
            }
            return;
        };
        if at > 0 {
            self.run_line(Stream::Stderr, &line[..at], out);
        }
        let rest = &line[at + marker.len()..];
        let (name, time) = result_of(rest);
        match marker {
            RUN => {
                self.current = Some(name.clone());
                self.output.clear();
                out.push(TestEvent::Started { suite: 0, name });
            }
            DISABLED => {
                out.push(self.finished(name, Outcome::Ignored, None, Some("disabled".into())));
            }
            // The summary repeats failed and skipped names: only the test
            // that runs ends.
            _ if self.current.as_deref() != Some(name.as_str()) => self.text(stream, line, out),
            OK => out.push(self.finished(name, Outcome::Passed, time, None)),
            FAILED => out.push(self.finished(name, Outcome::Failed, time, None)),
            _ => {
                // `path:9: Skipped`, then the reason.
                let why = self
                    .output
                    .lines()
                    .skip_while(|l| !l.ends_with(": Skipped"))
                    .nth(1)
                    .filter(|l| !l.trim().is_empty())
                    .map(str::to_string);
                out.push(self.finished(name, Outcome::Ignored, time, why));
            }
        }
    }

    fn text(&mut self, stream: Stream, line: &str, out: &mut Vec<TestEvent>) {
        if let Some(rest) = line.strip_prefix("[==========] ") {
            if let Some(count) = rest
                .strip_prefix("Running ")
                .and_then(|r| r.split(' ').next())
                .and_then(|n| n.parse().ok())
            {
                out.push(TestEvent::SuiteStarted {
                    suite: 0,
                    test_count: count,
                });
                return;
            }
            if rest.contains(" ran.") {
                // `(2 ms total)`
                self.summary.duration = rest
                    .rsplit_once('(')
                    .and_then(|(_, t)| t.strip_suffix(" ms total)"))
                    .and_then(|t| t.parse().ok())
                    .map(Duration::from_millis);
                self.ended = true;
                out.push(TestEvent::SuiteFinished {
                    suite: 0,
                    summary: self.summary.clone(),
                    listed: false,
                });
                return;
            }
        }
        out.push(TestEvent::Text {
            stream,
            line: line.to_string(),
        });
    }

    /// The report's events: each test's place, failures' reasons, and the
    /// results the text did not give (a run whose text could not be read).
    fn report_events(&mut self, out: &mut Vec<TestEvent>) {
        let Some(path) = &self.report else { return };
        let Ok(text) = std::fs::read_to_string(path) else {
            return;
        };
        let _ = std::fs::remove_file(path);
        let Ok(json) = serde_json::from_str::<Value>(&text) else {
            return;
        };
        for (name, test) in report_tests(&json) {
            let location = test
                .get("file")
                .and_then(Value::as_str)
                .zip(test.get("line").and_then(Value::as_u64))
                .map(|(file, line)| Location {
                    path: file.to_string(),
                    line: line as u32,
                    column: 1,
                });
            let result = test.get("result").and_then(Value::as_str).unwrap_or("");
            let status = test.get("status").and_then(Value::as_str).unwrap_or("");
            let failures: Vec<&str> = test
                .get("failures")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .filter_map(|f| f.get("failure").and_then(Value::as_str))
                .collect();
            out.push(TestEvent::Discovered {
                suite: 0,
                name: name.clone(),
                ignored: status == "NOTRUN",
                message: None,
                location,
            });
            if self.listing {
                continue;
            }
            if !self.finished.contains(&name) && (status == "RUN" || status == "NOTRUN") {
                let outcome = match (status, result) {
                    ("NOTRUN", _) | (_, "SKIPPED" | "SUPPRESSED") => Outcome::Ignored,
                    _ if !failures.is_empty() => Outcome::Failed,
                    _ => Outcome::Passed,
                };
                let ms = test
                    .get("time")
                    .and_then(Value::as_str)
                    .and_then(|t| t.strip_suffix('s'))
                    .and_then(|t| t.parse::<f64>().ok())
                    .map(Duration::from_secs_f64);
                let finished = self.finished(name.clone(), outcome, ms, None);
                out.push(finished);
            }
            if let Some(first) = failures.first() {
                let mut failure = gtest_report_failure(first);
                if failures.len() > 1 {
                    failure
                        .message
                        .push_str(&format!("\n\n(and {} more failures)", failures.len() - 1));
                }
                out.push(TestEvent::Failure {
                    suite: 0,
                    name,
                    failure,
                });
            }
        }
    }
}

/// Every test of a report or listing, by its full name.
pub fn report_tests(json: &Value) -> Vec<(String, &Value)> {
    let mut out = Vec::new();
    for suite in json
        .get("testsuites")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
    {
        let suite_name = suite.get("name").and_then(Value::as_str).unwrap_or("");
        for test in suite
            .get("testsuite")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let name = test.get("name").and_then(Value::as_str).unwrap_or("");
            out.push((format!("{suite_name}.{name}"), test));
        }
    }
    out
}

impl super::super::Reader for GtestReader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.announce(&mut out);
        if self.listing {
            if stream == Stream::Stdout && self.list_line(line, &mut out) {
                return out;
            }
            out.push(TestEvent::Text {
                stream,
                line: line.to_string(),
            });
            return out;
        }
        self.run_line(stream, line, &mut out);
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.announce(&mut out);
        self.report_events(&mut out);
        if self.listing {
            out.push(TestEvent::SuiteFinished {
                suite: 0,
                summary: Summary::default(),
                listed: true,
            });
        } else if !self.ended && self.current.is_none() && !self.finished.is_empty() {
            // The report brought the results the text did not.
            out.push(TestEvent::SuiteFinished {
                suite: 0,
                summary: self.summary.clone(),
                listed: false,
            });
        }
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
            "--gtest_filter=Math.*",
            "--gtest_color=yes",
            "--gtest_output=xml",
            "x",
        ]);
        let report = Path::new("/c/r.json");
        assert_eq!(
            run_args(&user, report),
            [
                "--gtest_filter=Math.*",
                "x",
                "--gtest_output=json:/c/r.json",
                "--gtest_color=no"
            ]
        );
        assert_eq!(
            list_args(&user, report),
            [
                "--gtest_filter=Math.*",
                "--gtest_list_tests",
                "--gtest_output=json:/c/r.json"
            ]
        );
        assert_eq!(
            filtered(&user, &filter_of(&["Math.Subs", "Nums/P.Even/1"])),
            [
                "--gtest_color=yes",
                "--gtest_output=xml",
                "x",
                "--gtest_filter=Math.Subs:Nums/P.Even/1"
            ]
        );
        assert_eq!(group_filter("Fix"), "Fix.*:*/Fix.*:Fix/*:*/Fix/*");
        assert_eq!(glob(r".*/P\.Even/.*"), "*/P.Even/*");
        assert_eq!(glob(r"Ty/.*\.Zero"), "Ty/*.Zero");
        assert!(is_full_name("Nums/P.Even/1"));
        assert!(is_full_name("Math.Adds"));
        assert!(!is_full_name("adds two numbers"));
        assert!(!is_full_name("a.b.c"));
        assert_eq!(
            result_of("Nums/P.Even/1, where GetParam() = 3 (12 ms)"),
            ("Nums/P.Even/1".to_string(), Some(Duration::from_millis(12)))
        );
    }

    fn feed(reader: &mut GtestReader, text: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        for line in text.lines() {
            out.extend(reader.feed(Stream::Stdout, line));
        }
        out.extend(reader.finish());
        out
    }

    #[test]
    fn the_text_gives_results_and_the_summary_repeats_none() {
        let mut reader = GtestReader::new(Suite::named("unit"), None, false);
        let events = feed(
            &mut reader,
            "Running main()\n[==========] Running 3 tests from 1 test suite.\n[ RUN      ] Math.Adds\n\
             hello[       OK ] Math.Adds (1 ms)\n[ RUN      ] Math.Subs\n/w/u.cpp:6: Failure\nx\n\
             [  FAILED  ] Math.Subs (0 ms)\n[ RUN      ] Math.Skips\n/w/u.cpp:9: Skipped\nnot today\n\n\
             [  SKIPPED ] Math.Skips (0 ms)\n[ DISABLED ] Math.DISABLED_Off\n\
             [==========] 3 tests from 1 test suite ran. (2 ms total)\n[  FAILED  ] Math.Subs\n",
        );
        let finished: Vec<(String, Outcome, Option<String>)> = events
            .iter()
            .filter_map(|e| match e {
                TestEvent::Finished {
                    name,
                    outcome,
                    message,
                    ..
                } => Some((name.clone(), *outcome, message.clone())),
                _ => None,
            })
            .collect();
        assert_eq!(
            finished,
            vec![
                ("Math.Adds".into(), Outcome::Passed, None),
                ("Math.Subs".into(), Outcome::Failed, None),
                (
                    "Math.Skips".into(),
                    Outcome::Ignored,
                    Some("not today".into())
                ),
                (
                    "Math.DISABLED_Off".into(),
                    Outcome::Ignored,
                    Some("disabled".into())
                ),
            ]
        );
        assert!(events.contains(&TestEvent::Output {
            suite: 0,
            name: "Math.Adds".into(),
            text: "hello\n".into()
        }));
        assert!(events.iter().any(|e| matches!(
            e,
            TestEvent::SuiteFinished { summary, .. } if summary.failed == 1 && summary.passed == 1
        )));
        // The summary's repeated name is text.
        assert!(
            matches!(events.last(), Some(TestEvent::Text { line, .. }) if line.contains("Math.Subs"))
        );
    }

    #[test]
    fn a_listing_names_each_test_under_its_suite() {
        let mut reader = GtestReader::new(Suite::named("unit"), None, true);
        let events = feed(
            &mut reader,
            "Running main()\nMath.\n  Adds\n  DISABLED_Off\nTy/0.  # TypeParam = int\n  Zero\n\
             Nums/P.\n  Even/0  # GetParam() = 2\n",
        );
        let names: Vec<(String, bool)> = events
            .iter()
            .filter_map(|e| match e {
                TestEvent::Discovered { name, ignored, .. } => Some((name.clone(), *ignored)),
                _ => None,
            })
            .collect();
        assert_eq!(
            names,
            vec![
                ("Math.Adds".into(), false),
                ("Math.DISABLED_Off".into(), true),
                ("Ty/0.Zero".into(), false),
                ("Nums/P.Even/0".into(), false),
            ]
        );
        assert!(matches!(
            events.last(),
            Some(TestEvent::SuiteFinished { listed: true, .. })
        ));
    }

    #[test]
    fn the_report_brings_places_and_failures() {
        let dir = tempfile::tempdir().unwrap();
        let report = dir.path().join("r.json");
        std::fs::write(
            &report,
            r#"{"testsuites":[{"name":"Math","testsuite":[
              {"name":"Subs","file":"/w/u.cpp","line":5,"status":"RUN","result":"COMPLETED","time":"0.001s",
               "failures":[{"failure":"/w/u.cpp:6\nExpected equality of these values:\n  a\n    Which is: 2\n  3\n","type":""}]},
              {"name":"Lost","file":"/w/u.cpp","line":9,"status":"RUN","result":"COMPLETED","time":"0s"}]}]}"#,
        )
        .unwrap();
        let mut reader = GtestReader::new(Suite::named("unit"), Some(report.clone()), false);
        let events = feed(
            &mut reader,
            "[ RUN      ] Math.Subs\n[  FAILED  ] Math.Subs (0 ms)\n",
        );
        assert!(!report.exists());
        let failure = events
            .iter()
            .find_map(|e| match e {
                TestEvent::Failure { name, failure, .. } if name == "Math.Subs" => Some(failure),
                _ => None,
            })
            .unwrap();
        assert_eq!(failure.location.as_ref().unwrap().line, 6);
        assert_eq!(failure.comparison.as_ref().unwrap().right, "2");
        assert!(events.iter().any(|e| matches!(
            e,
            TestEvent::Discovered { name, location: Some(l), .. } if name == "Math.Subs" && l.line == 5
        )));
        // A test the text never ended is ended by the report.
        assert!(events.iter().any(|e| matches!(
            e,
            TestEvent::Finished { name, outcome: Outcome::Passed, .. } if name == "Math.Lost"
        )));
    }
}
