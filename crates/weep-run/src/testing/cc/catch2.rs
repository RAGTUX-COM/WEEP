//! Catch2's binaries (v3; v2's XML is the same in what is read here): the
//! arguments of a run, a listing and a rerun, and the reader of their
//! output.
//!
//! A run reports through Catch2's `xml` reporter on standard output, which
//! Catch2 streams as the tests run (3.14):
//!
//! ```text
//! <Catch2TestRun name="unit" ...>
//!   <TestCase name="adds" tags="[math]" filename="/w/ca.cpp" line="5">
//!     <Section name="two" filename=... line=...>
//!       <Expression success="false" type="CHECK" filename="/w/ca.cpp" line="8">
//!         <Original>add(a, 1) == 3</Original>
//!         <Expanded>2 == 3</Expanded>
//!       </Expression>
//!     </Section>
//!     <OverallResult success="false" skips="0" durationInSeconds="3.1e-05">
//!       <StdOut>...</StdOut>
//!     </OverallResult>
//!   </TestCase>
//!   <OverallResults successes="5" failures="3" .../>
//! </Catch2TestRun>
//! ```
//!
//! The test's own standard output and error are captured into the report,
//! so nothing else comes on standard output while the tests run. A listing
//! (`--list-tests --reporter xml`) gives `<TestCase>` elements with `Name`
//! and `SourceInfo`'s `File` and `Line`.
//!
//! A test is a test case, and each section it entered a test inside it,
//! named by the way there ([`SECTION`]: `sections › two › deep`). Catch2
//! runs a case once per leaf section, so a section may come several times:
//! its results are one, told when the case ends, and a section's failure
//! is also that of every section around it and of the case. A listing
//! names the cases alone (Catch2 finds sections by running them). A
//! case's name is free text, and Catch2's test spec reads `,` as "or",
//! `[` as a tag and `\` as an escape, so names are escaped
//! ([`spec_name`]).

use super::super::event::{Outcome, Stream, Suite, Summary, TestEvent};
use super::super::failure::{Failure, Location};
use super::super::runner::TestPath;
use super::failures::{catch2_block, catch2_comparison};
use super::xml::{Token, XmlStream};
use std::collections::HashSet;
use std::time::Duration;

/// Catch2's own flags that tell its binaries from others' (long forms
/// only: the short ones, `-s`, `-c`, `-d`, are any program's).
pub const FLAGS: [&str; 13] = [
    "--section",
    "--reporter",
    "--rng-seed",
    "--order",
    "--durations",
    "--min-duration",
    "--colour-mode",
    "--use-colour",
    "--skip-benchmarks",
    "--shard-count",
    "--shard-index",
    "--allow-running-no-tests",
    "--warn",
];

/// Flags that make a run something the Tests tool does not follow: it
/// lists, or prints its help.
pub const NOT_FOLLOWED: [&str; 10] = [
    "--list-tests",
    "--list-tags",
    "--list-reporters",
    "--list-listeners",
    "--list-test-names-only",
    "--libidentify",
    "--help",
    "-h",
    "-?",
    "-l",
];

/// Options that take a value as the next argument.
const WITH_VALUE: [&str; 26] = [
    "-r",
    "--reporter",
    "-o",
    "--out",
    "-c",
    "--section",
    "-d",
    "--durations",
    "-D",
    "--min-duration",
    "-n",
    "--name",
    "-w",
    "--warn",
    "-x",
    "--abortx",
    "-f",
    "--input-file",
    "--order",
    "--rng-seed",
    "--colour-mode",
    "--use-colour",
    "-v",
    "--verbosity",
    "--shard-count",
    "--shard-index",
];

/// `args` read as Catch2's: (options with their values, the test spec's
/// words).
fn split(args: &[String]) -> (Vec<Vec<String>>, Vec<String>) {
    let mut options = Vec::new();
    let mut spec = Vec::new();
    let mut it = args.iter();
    while let Some(arg) = it.next() {
        if arg.starts_with('-') && arg.len() > 1 {
            let mut option = vec![arg.clone()];
            let takes = WITH_VALUE.contains(&arg.as_str())
                || arg.starts_with("--benchmark-")
                    && !arg.contains('=')
                    && arg != "--benchmark-no-analysis";
            if takes {
                option.extend(it.next().cloned());
            }
            options.push(option);
        } else {
            spec.push(arg.clone());
        }
    }
    (options, spec)
}

fn join(options: Vec<Vec<String>>) -> Vec<String> {
    options.into_iter().flatten().collect()
}

/// `options` without those spelled `names` (and their values).
fn drop(options: Vec<Vec<String>>, names: &[&str]) -> Vec<Vec<String>> {
    options
        .into_iter()
        .filter(|o| {
            !names
                .iter()
                .any(|n| o[0] == *n || o[0].starts_with(&format!("{n}=")))
        })
        .collect()
}

/// What the reader needs taken out of the user's arguments: other
/// reporters and outputs, colour, durations.
const REPORTING: [&str; 8] = [
    "-r",
    "--reporter",
    "-o",
    "--out",
    "-d",
    "--durations",
    "--colour-mode",
    "--use-colour",
];

/// The arguments of a run whose results WEEP reads: the user's, reporting
/// as XML on standard output, with each case's time.
pub fn run_args(user: &[String]) -> Vec<String> {
    let (options, spec) = split(user);
    let mut args = join(drop(options, &REPORTING));
    args.extend([
        "--reporter".into(),
        "xml".into(),
        "--durations".into(),
        "yes".into(),
    ]);
    args.extend(spec);
    args
}

/// The arguments of a listing of the cases `user` selects.
pub fn list_args(user: &[String]) -> Vec<String> {
    let (_, spec) = split(user);
    let mut args = vec![
        "--list-tests".to_string(),
        "--reporter".into(),
        "xml".into(),
    ];
    args.extend(spec);
    args
}

/// `user` with its test spec and sections replaced by `spec` (one word).
pub fn filtered(user: &[String], spec: &str) -> Vec<String> {
    let (options, _) = split(user);
    let mut args = join(drop(options, &["-c", "--section"]));
    args.push(spec.to_string());
    args
}

/// A case's name as Catch2's test spec reads it literally: `\`, `,`, `[`
/// and `]` escaped by a backslash.
pub fn spec_name(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for c in name.chars() {
        if matches!(c, '\\' | ',' | '[' | ']') {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

/// The spec that runs exactly the cases `names`.
pub fn spec_of(names: &[&str]) -> String {
    names
        .iter()
        .map(|n| spec_name(n))
        .collect::<Vec<_>>()
        .join(",")
}

/// Between a case's name and its sections' in a test's name. A case whose
/// own title holds it reads as a section where a case of the title's start
/// exists; no other way tells them apart in one name.
pub const SECTION: &str = " › ";

/// A test's name as its case's and its sections'.
pub fn case_of(name: &str) -> (&str, Vec<&str>) {
    let mut parts = name.split(SECTION);
    (parts.next().unwrap_or_default(), parts.collect())
}

/// A section's name in parts: inside the innermost section around it that
/// is a test of the run, else its case. `None` for a case's own name.
pub fn section_path(name: &str) -> Option<TestPath> {
    let parts: Vec<&str> = name.split(SECTION).collect();
    if parts.len() < 2 {
        return None;
    }
    let within = (1..parts.len())
        .rev()
        .map(|at| (parts[..at].join(SECTION), parts[at..].join(SECTION)))
        .collect();
    Some(TestPath {
        within,
        ..TestPath::plain(name)
    })
}

/// `user` narrowed to the test `name`: its case, and `-c` for each section.
pub fn narrowed(user: &[String], name: &str) -> Vec<String> {
    let (case, sections) = case_of(name);
    let mut args = filtered(user, &spec_name(case));
    for section in sections {
        args.extend(["-c".to_string(), section.to_string()]);
    }
    args
}

/// A pattern of `weep_syntax`'s test calls (an escaped regular expression
/// whose `.*` stands for what the run fills in: a template's type) as a
/// spec word, whose `*` is any text at either end.
pub fn glob(pattern: &str) -> String {
    let mut out = String::new();
    let mut chars = pattern.chars().peekable();
    while let Some(c) = chars.next() {
        match c {
            '\\' => {
                if let Some(next) = chars.next() {
                    out.push_str(&spec_name(&next.to_string()));
                }
            }
            '.' if chars.peek() == Some(&'*') => {
                chars.next();
                out.push('*');
            }
            c => out.push_str(&spec_name(&c.to_string())),
        }
    }
    out
}

/// A failure found inside a case, kept until the case ends.
#[derive(Debug, Default)]
struct Pending {
    kind: String,
    location: Option<Location>,
    original: String,
    expanded: String,
    message: String,
}

impl Pending {
    /// As Catch2's console reporter would print it; nothing without a place.
    fn block(&self) -> String {
        let Some(location) = &self.location else {
            return String::new();
        };
        let mut out = String::new();
        if self.original.is_empty() {
            out.push_str(&format!(
                "{}:{}: FAILED:\n{}\n  {}\n",
                location.path, location.line, self.kind, self.message
            ));
        } else {
            out.push_str(&catch2_block(
                location,
                &self.kind,
                &self.original,
                &self.expanded,
            ));
            if !self.message.is_empty() {
                out.push_str(&format!("with message:\n  {}\n", self.message));
            }
        }
        out.push('\n');
        out
    }

    fn failure(&self) -> Failure {
        let message = if self.original.is_empty() {
            format!("{}\n  {}", self.kind, self.message)
        } else {
            let mut m = format!("{}( {} )", self.kind, self.original);
            if !self.expanded.is_empty() && self.expanded != self.original {
                m.push_str(&format!("\nwith expansion:\n  {}", self.expanded));
            }
            if !self.message.is_empty() {
                m.push_str(&format!("\nwith message:\n  {}", self.message));
            }
            m
        };
        Failure {
            location: self.location.clone(),
            message,
            comparison: catch2_comparison(&self.original, &self.expanded),
        }
    }
}

/// A section of the case that runs, all its times as one.
#[derive(Debug, Default)]
struct Section {
    /// The test's whole name.
    name: String,
    failed: bool,
    /// Skipped each time it ran; `None` before it told a result.
    skipped: Option<bool>,
    duration: Option<Duration>,
    /// The case's failures inside it, by their place in the list.
    failures: Vec<usize>,
}

/// A result's `durationInSeconds`.
fn seconds(token: &Token) -> Option<Duration> {
    token
        .attr("durationInSeconds")
        .and_then(|t| t.parse::<f64>().ok())
        .filter(|t| t.is_finite() && *t >= 0.0)
        .map(Duration::from_secs_f64)
}

/// The element whose text is being read.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Reading {
    Nothing,
    Original,
    Expanded,
    /// An exception's, a `FAIL`'s, a fatal signal's message.
    Message,
    Info,
    Skip,
    StdOut,
    StdErr,
    // A listing's.
    Name,
    File,
    Line,
}

/// Reads a run of a Catch2 binary through its XML reporter, or its
/// listing.
#[derive(Debug)]
pub struct Catch2Reader {
    suite: Suite,
    listing: bool,
    xml: XmlStream,
    /// The document started (`<?xml` or its root); lines before it are the
    /// program's own.
    started: bool,
    /// The root ended: what follows is the program's own.
    ended: bool,
    announced: bool,
    reading: Reading,
    text: String,
    /// The case that runs: its name, place, sections, failures, output.
    case: Option<String>,
    /// The sections being run, outermost first: places in `entered`.
    sections: Vec<usize>,
    /// The sections the case has entered.
    entered: Vec<Section>,
    failures: Vec<Pending>,
    info: Vec<String>,
    skip: Option<String>,
    stdout: String,
    stderr: String,
    outcome: Option<(bool, bool, Option<Duration>)>,
    // A listing's case.
    name: String,
    file: String,
    line: String,
    finished: HashSet<String>,
    summary: Summary,
}

impl Catch2Reader {
    pub fn new(suite: Suite, listing: bool) -> Catch2Reader {
        Catch2Reader {
            suite,
            listing,
            xml: XmlStream::default(),
            started: false,
            ended: false,
            announced: false,
            reading: Reading::Nothing,
            text: String::new(),
            case: None,
            sections: Vec::new(),
            entered: Vec::new(),
            failures: Vec::new(),
            info: Vec::new(),
            skip: None,
            stdout: String::new(),
            stderr: String::new(),
            outcome: None,
            name: String::new(),
            file: String::new(),
            line: String::new(),
            finished: HashSet::new(),
            summary: Summary::default(),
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

    fn place(token: &Token) -> Option<Location> {
        let path = token.attr("filename")?;
        let line = token.attr("line")?.parse().ok()?;
        Some(Location {
            path: path.to_string(),
            line,
            column: 1,
        })
    }

    fn token(&mut self, token: Token, out: &mut Vec<TestEvent>) {
        match &token {
            Token::Text(text) => {
                if self.reading != Reading::Nothing {
                    self.text.push_str(text);
                }
            }
            Token::Start { name, empty, .. } => {
                let name = name.clone();
                self.start(&name, &token, *empty, out);
            }
            Token::End { name } => {
                let name = name.clone();
                self.end(&name, out);
            }
        }
    }

    /// A failure, the case's and that of every section around it.
    fn fail(&mut self, failure: Pending) {
        for ix in &self.sections {
            self.entered[*ix].failures.push(self.failures.len());
        }
        self.failures.push(failure);
    }

    /// The case's sections as tests that ended.
    fn end_sections(&mut self, out: &mut Vec<TestEvent>) {
        self.sections.clear();
        for section in std::mem::take(&mut self.entered) {
            // One that told no result (cut short) failed where it says so.
            let failed =
                section.failed || section.skipped.is_none() && !section.failures.is_empty();
            let outcome = match (failed, section.skipped) {
                (true, _) => Outcome::Failed,
                (false, Some(true)) => Outcome::Ignored,
                (false, _) => Outcome::Passed,
            };
            let failures = || section.failures.iter().map(|ix| &self.failures[*ix]);
            out.push(TestEvent::Finished {
                suite: 0,
                name: section.name.clone(),
                outcome,
                duration: section.duration,
                output: Some(failures().map(Pending::block).collect()),
                message: None,
            });
            if let (Some(first), Outcome::Failed) = (failures().next(), outcome) {
                out.push(TestEvent::Failure {
                    suite: 0,
                    name: section.name.clone(),
                    failure: first.failure(),
                });
            }
        }
    }

    fn read(&mut self, what: Reading) {
        self.reading = what;
        self.text.clear();
    }

    fn start(&mut self, name: &str, token: &Token, empty: bool, out: &mut Vec<TestEvent>) {
        match name {
            "Catch2TestRun" | "Catch" | "Group" if !self.listing => {
                if !empty && name != "Group" {
                    out.push(TestEvent::SuiteStarted {
                        suite: 0,
                        test_count: 0,
                    });
                }
            }
            "TestCase" if self.listing => {
                self.name.clear();
                self.file.clear();
                self.line.clear();
            }
            "Name" if self.listing => self.read(Reading::Name),
            "File" if self.listing => self.read(Reading::File),
            "Line" if self.listing => self.read(Reading::Line),
            "TestCase" => {
                let case = token.attr("name").unwrap_or_default().to_string();
                self.sections.clear();
                self.entered.clear();
                self.failures.clear();
                self.info.clear();
                self.skip = None;
                self.stdout.clear();
                self.stderr.clear();
                self.outcome = None;
                out.push(TestEvent::Discovered {
                    suite: 0,
                    name: case.clone(),
                    ignored: false,
                    message: None,
                    location: Self::place(token),
                });
                out.push(TestEvent::Started {
                    suite: 0,
                    name: case.clone(),
                });
                self.case = Some(case);
            }
            // Outside a case: the run's own totals, which the reader counts
            // itself.
            _ if self.case.is_none() => {}
            "Section" if !empty => {
                let own = token.attr("name").unwrap_or_default().trim();
                let outer = match (self.sections.last(), &self.case) {
                    (Some(ix), _) => self.entered[*ix].name.as_str(),
                    (None, Some(case)) => case.as_str(),
                    (None, None) => "",
                };
                let name = format!("{outer}{SECTION}{own}");
                let ix = match self.entered.iter().position(|s| s.name == name) {
                    Some(ix) => ix,
                    None => {
                        out.push(TestEvent::Discovered {
                            suite: 0,
                            name: name.clone(),
                            ignored: false,
                            message: None,
                            location: Self::place(token),
                        });
                        out.push(TestEvent::Started {
                            suite: 0,
                            name: name.clone(),
                        });
                        self.entered.push(Section {
                            name,
                            ..Section::default()
                        });
                        self.entered.len() - 1
                    }
                };
                self.sections.push(ix);
            }
            // A section's own end (a case's is `OverallResult`).
            "OverallResults" => {
                if let Some(ix) = self.sections.last() {
                    let count = |key: &str| {
                        token
                            .attr(key)
                            .and_then(|n| n.parse::<u64>().ok())
                            .unwrap_or(0)
                    };
                    let section = &mut self.entered[*ix];
                    section.failed |= count("failures") > 0;
                    let skipped = token.attr("skipped") == Some("true");
                    section.skipped = Some(section.skipped.unwrap_or(true) && skipped);
                    if let Some(time) = seconds(token) {
                        section.duration = Some(section.duration.unwrap_or_default() + time);
                    }
                }
            }
            "Expression" if token.attr("success") == Some("false") => {
                self.fail(Pending {
                    kind: token.attr("type").unwrap_or("CHECK").to_string(),
                    location: Self::place(token),
                    ..Pending::default()
                });
            }
            "Original" => self.read(Reading::Original),
            "Expanded" => self.read(Reading::Expanded),
            "Exception" | "FatalErrorCondition" | "Failure" => {
                let kind = match name {
                    "Exception" => "due to unexpected exception with message:",
                    "FatalErrorCondition" => "due to a fatal error condition:",
                    _ => "explicitly with message:",
                };
                self.fail(Pending {
                    kind: kind.to_string(),
                    location: Self::place(token),
                    ..Pending::default()
                });
                if !empty {
                    self.read(Reading::Message);
                }
            }
            "Info" | "Warning" => self.read(Reading::Info),
            "Skip" => {
                self.skip = Some(String::new());
                if !empty {
                    self.read(Reading::Skip);
                }
            }
            "StdOut" => self.read(Reading::StdOut),
            "StdErr" => self.read(Reading::StdErr),
            "OverallResult" => {
                let success = token.attr("success") != Some("false");
                let skipped = token
                    .attr("skips")
                    .and_then(|s| s.parse::<u32>().ok())
                    .is_some_and(|s| s > 0);
                self.outcome = Some((success, skipped, seconds(token)));
            }
            _ => {}
        }
    }

    fn end(&mut self, name: &str, out: &mut Vec<TestEvent>) {
        let text = std::mem::take(&mut self.text);
        let reading = std::mem::replace(&mut self.reading, Reading::Nothing);
        let trimmed = text.trim().to_string();
        match (name, reading) {
            ("Name", Reading::Name) => self.name = trimmed,
            ("File", Reading::File) => self.file = trimmed,
            ("Line", Reading::Line) => self.line = trimmed,
            ("TestCase", _) if self.listing => {
                let location = self.line.parse().ok().map(|line| Location {
                    path: self.file.clone(),
                    line,
                    column: 1,
                });
                out.push(TestEvent::Discovered {
                    suite: 0,
                    name: std::mem::take(&mut self.name),
                    ignored: false,
                    message: None,
                    location,
                });
            }
            ("Original", _) => {
                if let Some(f) = self.failures.last_mut() {
                    f.original = trimmed;
                }
            }
            ("Expanded", _) => {
                if let Some(f) = self.failures.last_mut() {
                    f.expanded = trimmed;
                }
            }
            ("Exception" | "FatalErrorCondition" | "Failure", _) => {
                if let Some(f) = self.failures.last_mut() {
                    f.message = trimmed;
                }
            }
            ("Info" | "Warning", _) => self.info.push(trimmed),
            ("Skip", _) => self.skip = Some(trimmed),
            ("StdOut", _) => self.stdout = text.trim_matches('\n').trim_end().to_string(),
            ("StdErr", _) => self.stderr = text.trim_matches('\n').trim_end().to_string(),
            ("Section", _) => {
                self.sections.pop();
            }
            ("Expression", _) => {
                // The messages given before it (`INFO`) are its own.
                if let Some(f) = self.failures.last_mut() {
                    if f.message.is_empty() && !self.info.is_empty() {
                        f.message = self.info.join("\n");
                    }
                }
                self.info.clear();
            }
            ("TestCase", _) => self.end_case(out),
            _ => {}
        }
    }

    fn end_case(&mut self, out: &mut Vec<TestEvent>) {
        let Some(name) = self.case.take() else { return };
        self.end_sections(out);
        let (success, skipped, duration) = self.outcome.take().unwrap_or((false, false, None));
        let outcome = match (success, skipped) {
            (true, true) => Outcome::Ignored,
            (true, false) => Outcome::Passed,
            _ => Outcome::Failed,
        };
        match outcome {
            Outcome::Passed => self.summary.passed += 1,
            Outcome::Failed => self.summary.failed += 1,
            Outcome::Ignored => self.summary.ignored += 1,
        }
        // The output as Catch2's console reporter would print it.
        let mut output = String::new();
        for f in &self.failures {
            output.push_str(&f.block());
        }
        for text in [&self.stdout, &self.stderr] {
            if !text.is_empty() {
                output.push_str(text);
                output.push('\n');
            }
        }
        let failure = self.failures.first().map(Pending::failure);
        self.finished.insert(name.clone());
        out.push(TestEvent::Finished {
            suite: 0,
            name: name.clone(),
            outcome,
            duration,
            output: Some(output),
            message: if outcome == Outcome::Ignored {
                self.skip.take().filter(|s| !s.is_empty())
            } else {
                None
            },
        });
        if let (Some(failure), Outcome::Failed) = (failure, outcome) {
            out.push(TestEvent::Failure {
                suite: 0,
                name,
                failure,
            });
        }
    }
}

impl super::super::Reader for Catch2Reader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.announce(&mut out);
        let text = |out: &mut Vec<TestEvent>| {
            out.push(TestEvent::Text {
                stream,
                line: line.to_string(),
            })
        };
        if stream == Stream::Stderr || self.ended {
            text(&mut out);
            return out;
        }
        if !self.started {
            let head = line.trim_start();
            if !(head.starts_with("<?xml")
                || head.starts_with("<Catch")
                || head.starts_with("<MatchingTests"))
            {
                text(&mut out);
                return out;
            }
            self.started = true;
        }
        for token in self.xml.feed(&format!("{line}\n")) {
            let root_end = matches!(
                &token,
                Token::End { name } if name == "Catch2TestRun" || name == "Catch" || name == "MatchingTests"
            );
            self.token(token, &mut out);
            if root_end {
                self.ended = true;
                if !self.listing {
                    out.push(TestEvent::SuiteFinished {
                        suite: 0,
                        summary: self.summary.clone(),
                        listed: false,
                    });
                }
            }
        }
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.announce(&mut out);
        for token in self.xml.finish() {
            self.token(token, &mut out);
        }
        if self.listing {
            out.push(TestEvent::SuiteFinished {
                suite: 0,
                summary: Summary::default(),
                listed: true,
            });
        }
        // A case still open crashed the binary: the tree stops it.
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
            "adds", "-c", "one", "-r", "console", "--order", "decl", "-s",
        ]);
        assert_eq!(
            run_args(&user),
            [
                "-c",
                "one",
                "--order",
                "decl",
                "-s",
                "--reporter",
                "xml",
                "--durations",
                "yes",
                "adds"
            ]
        );
        assert_eq!(
            list_args(&user),
            ["--list-tests", "--reporter", "xml", "adds"]
        );
        assert_eq!(
            filtered(&user, &spec_of(&["subs, with comma [x]", "a\\b"])),
            [
                "-r",
                "console",
                "--order",
                "decl",
                "-s",
                r"subs\, with comma \[x\],a\\b"
            ]
        );
        assert_eq!(glob(r"tmpl \- .*"), "tmpl - *");
        assert_eq!(glob(r"a\[x\] .*"), r"a\[x\] *");
    }

    fn feed(reader: &mut Catch2Reader, text: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        for line in text.lines() {
            out.extend(reader.feed(Stream::Stdout, line));
        }
        out.extend(reader.finish());
        out
    }

    const RUN: &str = r#"Randomness seeded
<?xml version="1.0" encoding="UTF-8"?>
<Catch2TestRun name="ca" rng-seed="1" xml-format-version="3" catch2-version="3.14.0">
  <TestCase name="adds" tags="[math]" filename="/w/ca.cpp" line="5">
    <OverallResult success="true" skips="0" durationInSeconds="0.5">
      <StdOut>
out of adds
      </StdOut>
    </OverallResult>
  </TestCase>
  <TestCase name="a &lt; b, c" filename="/w/ca.cpp" line="10">
    <Section name="two" filename="/w/ca.cpp" line="12">
      <Expression success="false" type="REQUIRE" filename="/w/ca.cpp" line="13">
        <Original>
          add(1, 1) == 3
        </Original>
        <Expanded>
          2 == 3
        </Expanded>
      </Expression>
    </Section>
    <OverallResult success="false" skips="0"/>
  </TestCase>
  <TestCase name="skipped" filename="/w/ca.cpp" line="21">
    <Skip filename="/w/ca.cpp" line="21">
      not today
    </Skip>
    <OverallResult success="true" skips="1"/>
  </TestCase>
  <TestCase name="throws" filename="/w/ca.cpp" line="24">
    <Exception filename="/w/ca.cpp" line="24">
      boom
    </Exception>
    <OverallResult success="false" skips="0"/>
  </TestCase>
  <OverallResults successes="5" failures="3" expectedFailures="0" skips="1"/>
</Catch2TestRun>
after"#;

    #[test]
    fn a_section_is_a_test_inside_its_case() {
        assert_eq!(case_of("a › b › c"), ("a", vec!["b", "c"]));
        assert_eq!(case_of("a > b"), ("a > b", vec![]));
        assert_eq!(section_path("adds"), None);
        let path = section_path("a › b › c").unwrap();
        let within: Vec<(&str, &str)> = path
            .within
            .iter()
            .map(|(o, l)| (o.as_str(), l.as_str()))
            .collect();
        assert_eq!(within, [("a › b", "c"), ("a", "b › c")]);
        assert_eq!(
            narrowed(&strings(&["old", "-c", "x", "-s"]), "a, b › one"),
            ["-s", r"a\, b", "-c", "one"]
        );
        // `two` runs once for each section inside it: one row, its times
        // together, failed as one of them did.
        let section = |name: &str, line: u32, inner: &str, failures: u32| {
            format!(
                "<Section name=\"{name}\" filename=\"/w/a.cpp\" line=\"{line}\">\n{inner}\n\
                 <OverallResults successes=\"1\" failures=\"{failures}\" expectedFailures=\"0\" \
                 skipped=\"false\" durationInSeconds=\"0.25\"/>\n</Section>\n"
            )
        };
        let bad =
            "<Expression success=\"false\" type=\"CHECK\" filename=\"/w/a.cpp\" line=\"8\">\n\
                   <Original>\nx == 1\n</Original>\n<Expanded>\n2 == 1\n</Expanded>\n</Expression>";
        let run = format!(
            "<Catch2TestRun name=\"a\">\n<TestCase name=\"c\" filename=\"/w/a.cpp\" line=\"3\">\n\
             {}{}<OverallResult success=\"false\" skips=\"0\"/>\n</TestCase>\n</Catch2TestRun>",
            section("two", 5, &section("bad", 7, bad, 1), 1),
            section("two", 5, &section("good", 9, "", 0), 0),
        );
        let mut reader = Catch2Reader::new(Suite::named("a"), false);
        let mut ends = Vec::new();
        for event in feed(&mut reader, &run) {
            match event {
                TestEvent::Finished {
                    name,
                    outcome,
                    duration,
                    ..
                } => ends.push((name, outcome, duration.map(|d| d.as_millis()))),
                TestEvent::Failure { failure, .. } => {
                    assert_eq!(failure.location.unwrap().line, 8);
                }
                _ => {}
            }
        }
        assert_eq!(
            ends,
            [
                ("c › two".to_string(), Outcome::Failed, Some(500)),
                ("c › two › bad".to_string(), Outcome::Failed, Some(250)),
                ("c › two › good".to_string(), Outcome::Passed, Some(250)),
                ("c".to_string(), Outcome::Failed, None),
            ]
        );
    }

    #[test]
    fn a_run_gives_each_case_with_its_failure_and_output() {
        let mut reader = Catch2Reader::new(Suite::named("ca"), false);
        let events = feed(&mut reader, RUN);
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
                ("adds".into(), Outcome::Passed, None),
                ("a < b, c › two".into(), Outcome::Failed, None),
                ("a < b, c".into(), Outcome::Failed, None),
                ("skipped".into(), Outcome::Ignored, Some("not today".into())),
                ("throws".into(), Outcome::Failed, None),
            ]
        );
        let output = |name: &str| {
            events.iter().find_map(|e| match e {
                TestEvent::Finished {
                    name: n, output, ..
                } if n == name => output.clone(),
                _ => None,
            })
        };
        assert_eq!(output("adds").unwrap(), "out of adds\n");
        assert!(output("a < b, c")
            .unwrap()
            .starts_with("/w/ca.cpp:13: FAILED:\n  REQUIRE( add(1, 1) == 3 )"));
        let failures: Vec<&Failure> = events
            .iter()
            .filter_map(|e| match e {
                TestEvent::Failure { failure, .. } => Some(failure),
                _ => None,
            })
            .collect();
        // The section's and its case's are the same one.
        assert_eq!(failures.len(), 3);
        assert_eq!(failures[0], failures[1]);
        let failures = &failures[1..];
        assert_eq!(failures[0].location.as_ref().unwrap().line, 13);
        let c = failures[0].comparison.as_ref().unwrap();
        assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
        assert!(failures[1].message.contains("boom"));
        assert_eq!(failures[1].location.as_ref().unwrap().line, 24);
        assert!(events.contains(&TestEvent::Text {
            stream: Stream::Stdout,
            line: "Randomness seeded".into()
        }));
        assert!(events.contains(&TestEvent::Text {
            stream: Stream::Stdout,
            line: "after".into()
        }));
        assert!(events.iter().any(|e| matches!(
            e,
            TestEvent::Discovered { name, location: Some(l), .. } if name == "adds" && l.line == 5
        )));
        assert!(events
            .iter()
            .any(|e| matches!(e, TestEvent::SuiteFinished { listed: false, summary, .. } if summary.failed == 2)));
    }

    #[test]
    fn a_crash_leaves_the_case_started_and_unfinished() {
        let mut reader = Catch2Reader::new(Suite::named("ca"), false);
        let events = feed(
            &mut reader,
            "<?xml version=\"1.0\"?>\n<Catch2TestRun name=\"ca\">\n  <TestCase name=\"segv\" filename=\"/w/a.cpp\" line=\"3\">\n",
        );
        assert!(events
            .iter()
            .any(|e| matches!(e, TestEvent::Started { name, .. } if name == "segv")));
        assert!(!events
            .iter()
            .any(|e| matches!(e, TestEvent::Finished { .. })));
    }

    #[test]
    fn a_listing_names_each_case_with_its_place() {
        let mut reader = Catch2Reader::new(Suite::named("ca"), true);
        let events = feed(
            &mut reader,
            "<?xml version=\"1.0\" encoding=\"UTF-8\"?>\n<MatchingTests>\n  <TestCase>\n    <Name>tmpl - int</Name>\n\
             <ClassName/>\n    <Tags>[t]</Tags>\n    <SourceInfo>\n      <File>/w/ca.cpp</File>\n      <Line>23</Line>\n\
             </SourceInfo>\n  </TestCase>\n</MatchingTests>\n",
        );
        assert!(events.iter().any(|e| matches!(
            e,
            TestEvent::Discovered { name, location: Some(l), .. } if name == "tmpl - int" && l.line == 23 && l.path == "/w/ca.cpp"
        )));
        assert!(matches!(
            events.last(),
            Some(TestEvent::SuiteFinished { listed: true, .. })
        ));
    }
}
