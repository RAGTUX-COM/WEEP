//! pytest's and unittest's own text, read when WEEP's plugin or runner
//! could not be passed or said nothing, and why a failed test failed as
//! that text says it ([`failure`], the runner's dialect).
//!
//! - **pytest** ([`PytestReader`]), run with `-v -rA`: a line a test as it
//!   ends (`pkg/test_x.py::TestA::test_m PASSED [ 50%]`), its node id
//!   against the `rootdir:` of the header; then the sections at the end,
//!   `FAILURES`, `ERRORS` and `PASSES`, each test's under a title of its
//!   own (`____ TestA.test_m ____`), which become the test's output. No
//!   places for tests that pass, no times; a failed subtest makes its test
//!   failed by its section.
//! - **unittest** ([`UnittestReader`]), run with `-v`: `test_m
//!   (pkg.test_x.TestA.test_m) ... ok` on standard error as each test ends
//!   (the docstring's first line may stand on a line of its own before the
//!   result), then a block for each failure and error, which becomes the
//!   test's output. A test's file is the longest leading part of its name
//!   that is a `.py` file below the run's folder.
//!
//! Everything else the run prints is the console's.

use crate::testing::event::{Outcome, Stream, TestEvent};
use crate::testing::failure::{Assertion, Comparison, Failure, Location};
use crate::testing::runner::Reader;
use crate::testing::web::protocol::{finished, Files, FILE_ROW};
use crate::testing::web::SEPARATOR;
use std::path::PathBuf;

/// Terminal colours taken out: `PY_COLORS` or `FORCE_COLOR` may ask for
/// them whatever the output is.
pub fn plain(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    let mut chars = text.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\u{1b}' && chars.peek() == Some(&'[') {
            for c in chars.by_ref() {
                if c.is_ascii_alphabetic() {
                    break;
                }
            }
        } else {
            out.push(c);
        }
    }
    out
}

/// A pytest node id as its file and the names after it, split at `::`
/// outside a parametrized id's brackets (`test_x[a::b]` stays whole).
pub fn split_node_id(id: &str) -> (String, Vec<String>) {
    let Some(at) = id.find("::") else {
        return (id.to_string(), Vec::new());
    };
    let mut parts = Vec::new();
    let mut word = String::new();
    let mut depth = 0usize;
    let rest = &id[at + 2..];
    let mut i = 0;
    while i < rest.len() {
        let c = rest[i..].chars().next().unwrap_or_default();
        match c {
            '[' => depth += 1,
            ']' => depth = depth.saturating_sub(1),
            _ => {}
        }
        if depth == 0 && rest[i..].starts_with("::") {
            parts.push(std::mem::take(&mut word));
            i += 2;
            continue;
        }
        word.push(c);
        i += c.len_utf8();
    }
    parts.push(word);
    (id[..at].to_string(), parts)
}

/// pytest's result words in `-v` lines, and what each is.
const RESULTS: [(&str, Outcome); 6] = [
    ("PASSED", Outcome::Passed),
    ("FAILED", Outcome::Failed),
    ("ERROR", Outcome::Failed),
    ("SKIPPED", Outcome::Ignored),
    ("XFAIL", Outcome::Ignored),
    ("XPASS", Outcome::Passed),
];

/// One of pytest's `-v` result lines: the node id, the result and its
/// note (`SKIPPED (why)`, an expected failure's reason).
pub fn result_line(line: &str) -> Option<(String, Outcome, Option<String>)> {
    let mut text = line.trim_end();
    // The progress: `[ 50%]`, `[3/8]`.
    if text.ends_with(']') {
        if let Some(open) = text.rfind('[') {
            let inner = text[open + 1..text.len() - 1].trim();
            if inner.ends_with('%') || inner.contains('/') {
                text = text[..open].trim_end();
            }
        }
    }
    for (word, outcome) in RESULTS {
        let mark = format!(" {word}");
        let Some(at) = text.rfind(&mark) else {
            continue;
        };
        let after = &text[at + mark.len()..];
        if !(after.is_empty() || after.starts_with(" (")) {
            continue;
        }
        let id = text[..at].trim_end();
        let file = id.split("::").next().unwrap_or_default();
        if !id.contains("::") || file.is_empty() || file.contains(char::is_whitespace) {
            return None;
        }
        let note = after
            .trim()
            .strip_prefix('(')
            .and_then(|n| n.strip_suffix(')'))
            .map(str::to_string)
            .filter(|n| !n.is_empty());
        let note = match (word, note) {
            ("XFAIL", note) => Some(match note {
                Some(why) => format!("expected to fail: {why}"),
                None => "expected to fail".to_string(),
            }),
            (_, note) => note,
        };
        return Some((id.to_string(), outcome, note));
    }
    None
}

/// The section of pytest's report a line is in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Section {
    /// The header and the tests' lines.
    Run,
    Failures,
    Errors,
    Passes,
    /// The short summary, the counts, warnings.
    Other,
}

/// A test the run reported, and what its section title will be.
#[derive(Debug)]
struct Seen {
    suite: usize,
    name: String,
    /// pytest's title for it: the names after the file, joined by `.`.
    head: String,
    outcome: Outcome,
    told: bool,
}

/// Reads pytest's own `-v -rA` text.
#[derive(Debug)]
pub struct PytestReader {
    files: Files,
    rootdir: Option<PathBuf>,
    section: Section,
    block: Option<(String, Vec<String>)>,
    seen: Vec<Seen>,
}

/// `=== TITLE ===` with its title.
fn banner(line: &str) -> Option<&str> {
    let title = line.strip_prefix("==")?.strip_suffix("==")?;
    Some(title.trim_matches('=').trim())
}

/// `____ title ____` with its title; none for a traceback's `_ _ _` line.
fn head(line: &str) -> Option<&str> {
    let title = line.strip_prefix("__")?.strip_suffix("__")?;
    let title = title.trim_matches('_').trim();
    (!title.is_empty() && !title.chars().all(|c| c == '_' || c == ' ')).then_some(title)
}

impl PytestReader {
    pub fn new(root: PathBuf) -> PytestReader {
        PytestReader {
            files: Files::new(root),
            rootdir: None,
            section: Section::Run,
            block: None,
            seen: Vec::new(),
        }
    }

    fn file(&self, path: &str) -> String {
        let base = self.rootdir.as_deref().unwrap_or(self.files.root());
        base.join(path).to_string_lossy().into_owned()
    }

    fn result(
        &mut self,
        id: &str,
        outcome: Outcome,
        note: Option<String>,
        out: &mut Vec<TestEvent>,
    ) {
        let (file, parts) = split_node_id(id);
        let file = self.file(&file);
        let suite = self.files.suite(&file, None, out);
        let name = parts.join(SEPARATOR);
        let at = self
            .seen
            .iter()
            .position(|s| s.suite == suite && s.name == name);
        if at.is_none() {
            out.push(TestEvent::Started {
                suite,
                name: name.clone(),
            });
        }
        finished(suite, name.clone(), outcome, None, note, None, &[], out);
        match at {
            Some(at) => self.seen[at].outcome = outcome,
            None => self.seen.push(Seen {
                suite,
                name,
                head: parts.join("."),
                outcome,
                told: false,
            }),
        }
    }

    /// The section block that ended, as its test's output.
    fn flush(&mut self, out: &mut Vec<TestEvent>) {
        let Some((title, lines)) = self.block.take() else {
            return;
        };
        let mut text = lines.join("\n").trim_end().to_string();
        text.push('\n');
        let failing = matches!(self.section, Section::Failures | Section::Errors);
        if let Some(path) = title.strip_prefix("ERROR collecting ") {
            let file = self.file(path.trim());
            let suite = self.files.suite(&file, None, out);
            let name = FILE_ROW.to_string();
            out.push(TestEvent::Started {
                suite,
                name: name.clone(),
            });
            finished(
                suite,
                name.clone(),
                Outcome::Failed,
                None,
                None,
                None,
                &[],
                out,
            );
            out.push(TestEvent::Output { suite, name, text });
            return;
        }
        let title = title
            .strip_prefix("ERROR at setup of ")
            .or_else(|| title.strip_prefix("ERROR at teardown of "))
            .unwrap_or(&title);
        // A subtest's title has its values after the test's:
        // `TestA.test_m (i=2)`.
        let short = title
            .rsplit_once(" (")
            .filter(|_| title.ends_with(')'))
            .map(|(t, _)| t);
        let at = [Some(title), short].into_iter().flatten().find_map(|t| {
            self.seen
                .iter()
                .position(|s| s.head == t && !s.told)
                .or_else(|| self.seen.iter().position(|s| s.head == t))
        });
        let Some(at) = at else { return };
        let seen = &mut self.seen[at];
        seen.told = true;
        let (suite, name) = (seen.suite, seen.name.clone());
        if failing && seen.outcome != Outcome::Failed {
            seen.outcome = Outcome::Failed;
            finished(
                suite,
                name.clone(),
                Outcome::Failed,
                None,
                None,
                None,
                &[],
                out,
            );
        }
        out.push(TestEvent::Output { suite, name, text });
    }
}

impl Reader for PytestReader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        let line = plain(line);
        let text = |out: &mut Vec<TestEvent>| {
            out.push(TestEvent::Text {
                stream,
                line: line.clone(),
            })
        };
        if stream == Stream::Stderr {
            text(&mut out);
            return out;
        }
        if let Some(title) = banner(&line) {
            self.flush(&mut out);
            self.section = match title {
                "FAILURES" => Section::Failures,
                "ERRORS" => Section::Errors,
                "PASSES" => Section::Passes,
                // The header's own banner.
                t if t.starts_with("test session starts") => Section::Run,
                _ => Section::Other,
            };
            text(&mut out);
            return out;
        }
        match self.section {
            Section::Run => {
                if let Some(dir) = line.strip_prefix("rootdir: ") {
                    // pytest 6 put the configuration file on the same line.
                    let dir = dir.split(", configfile:").next().unwrap_or(dir).trim();
                    self.rootdir = Some(PathBuf::from(dir));
                }
                if let Some((id, outcome, note)) = result_line(&line) {
                    self.result(&id, outcome, note, &mut out);
                    return out;
                }
            }
            Section::Failures | Section::Errors | Section::Passes => {
                if let Some(title) = head(&line) {
                    self.flush(&mut out);
                    self.block = Some((title.to_string(), Vec::new()));
                } else if let Some((_, lines)) = &mut self.block {
                    lines.push(line.clone());
                }
            }
            Section::Other => {}
        }
        text(&mut out);
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.flush(&mut out);
        out
    }
}

/// unittest's hooks that fail outside any test, named in place of one.
const HOOKS: [&str; 4] = [
    "setUpClass",
    "tearDownClass",
    "setUpModule",
    "tearDownModule",
];

/// `name (id)` and what follows it.
fn described(text: &str) -> Option<(&str, &str, &str)> {
    let (name, rest) = text.split_once(" (")?;
    let (id, after) = rest.split_once(')')?;
    if name.is_empty() || name.contains(' ') || id.contains(' ') {
        return None;
    }
    Some((name, id, after))
}

/// A unittest test seen in this run.
#[derive(Debug)]
struct UnitSeen {
    suite: usize,
    name: String,
    outcome: Outcome,
}

/// Reads unittest's own `-v` text.
#[derive(Debug)]
pub struct UnittestReader {
    files: Files,
    /// A test described on its own line, whose docstring's line and result
    /// follow.
    pending: Option<(String, String)>,
    /// The failure block open: its header once read, its lines, whether
    /// the line of dashes under the header was passed.
    block: Option<(Option<String>, Vec<String>, bool)>,
    seen: Vec<UnitSeen>,
}

fn rule(line: &str, c: char) -> bool {
    line.len() >= 20 && line.chars().all(|x| x == c)
}

impl UnittestReader {
    pub fn new(root: PathBuf) -> UnittestReader {
        UnittestReader {
            files: Files::new(root),
            pending: None,
            block: None,
            seen: Vec::new(),
        }
    }

    /// The suite (a file, else a module) and the name of a test unittest
    /// calls `name (id)`.
    fn locate(&self, name: &str, id: &str) -> (String, String) {
        let mut parts: Vec<&str> = id.split('.').collect();
        if let Some(module) = id.strip_prefix("unittest.loader._FailedTest.") {
            return (module.to_string(), FILE_ROW.to_string());
        }
        if HOOKS.contains(&name) {
            // `setUpClass (pkg.mod.TestA)`: the class's module.
            let module = if name.ends_with("Class") {
                parts.pop();
                parts.join(".")
            } else {
                id.to_string()
            };
            let file = self.module_file(&module).unwrap_or(module);
            return (file, format!("{FILE_ROW} {name}"));
        }
        // Python before 3.11 named the class alone.
        if parts.last() != Some(&name) {
            parts.push(name);
        }
        let root = self.files.root();
        for k in (1..parts.len()).rev() {
            let file = root.join(format!("{}.py", parts[..k].join("/")));
            if file.is_file() {
                return (
                    file.to_string_lossy().into_owned(),
                    parts[k..].join(SEPARATOR),
                );
            }
        }
        let split = parts.len().saturating_sub(2).max(1).min(parts.len() - 1);
        (parts[..split].join("."), parts[split..].join(SEPARATOR))
    }

    fn module_file(&self, module: &str) -> Option<String> {
        let file = self
            .files
            .root()
            .join(format!("{}.py", module.replace('.', "/")));
        file.is_file().then(|| file.to_string_lossy().into_owned())
    }

    fn result(&mut self, name: &str, id: &str, status: &str, out: &mut Vec<TestEvent>) {
        let (outcome, note) = match status {
            "ok" => (Outcome::Passed, None),
            "FAIL" | "ERROR" => (Outcome::Failed, None),
            "unexpected success" => (
                Outcome::Failed,
                Some("passed, though expected to fail".to_string()),
            ),
            "expected failure" => (Outcome::Ignored, Some("expected to fail".to_string())),
            s if s.starts_with("skipped") => {
                let why = s["skipped".len()..].trim();
                let why = why
                    .strip_prefix('\'')
                    .and_then(|w| w.strip_suffix('\''))
                    .unwrap_or(why);
                (Outcome::Ignored, (!why.is_empty()).then(|| why.to_string()))
            }
            // A test whose subtests report under it: its result comes
            // with theirs.
            _ => return,
        };
        let (file, test) = self.locate(name, id);
        let suite = self.files.suite(&file, None, out);
        match self
            .seen
            .iter_mut()
            .find(|s| s.suite == suite && s.name == test)
        {
            // A subtest's result: the test failed when one of them did.
            Some(seen) => {
                if outcome == Outcome::Failed && seen.outcome != Outcome::Failed {
                    seen.outcome = outcome;
                    finished(suite, test, outcome, None, note, None, &[], out);
                }
            }
            None => {
                out.push(TestEvent::Started {
                    suite,
                    name: test.clone(),
                });
                finished(suite, test.clone(), outcome, None, note, None, &[], out);
                self.seen.push(UnitSeen {
                    suite,
                    name: test,
                    outcome,
                });
            }
        }
    }

    /// A failure block that ended, as its test's output.
    fn flush(&mut self, out: &mut Vec<TestEvent>) {
        let Some((Some(header), lines, _)) = self.block.take() else {
            return;
        };
        let Some((_, described_as)) = header.split_once(": ") else {
            return;
        };
        let Some((name, id, _)) = described(described_as) else {
            return;
        };
        let mut text = format!("{header}\n{}", lines.join("\n").trim_end());
        text.push('\n');
        // Never reported as a result (a module's or class's hook in a run
        // without `-v`): a failed row of its own.
        self.result(name, id, "FAIL", out);
        let (file, test) = self.locate(name, id);
        let suite = self.files.suite(&file, None, out);
        out.push(TestEvent::Output {
            suite,
            name: test,
            text,
        });
    }
}

impl Reader for UnittestReader {
    fn feed(&mut self, stream: Stream, line: &str) -> Vec<TestEvent> {
        let mut out = Vec::new();
        let line = plain(line);
        let text = |out: &mut Vec<TestEvent>| {
            out.push(TestEvent::Text {
                stream,
                line: line.clone(),
            })
        };
        if rule(&line, '=') {
            self.flush(&mut out);
            self.block = Some((None, Vec::new(), false));
            text(&mut out);
            return out;
        }
        if let Some((header, lines, under)) = &mut self.block {
            if header.is_none() {
                *header = Some(line.trim().to_string());
            } else if rule(&line, '-') {
                if *under {
                    // The line before `Ran N tests`.
                    self.flush(&mut out);
                } else {
                    *under = true;
                }
            } else {
                lines.push(line.clone());
            }
            text(&mut out);
            return out;
        }
        let body = line.trim();
        if let Some((description, status)) = body.rsplit_once(" ...") {
            let status = status.trim();
            match described(description) {
                Some((name, id, _)) => {
                    let (name, id) = (name.to_string(), id.to_string());
                    self.pending = None;
                    self.result(&name, &id, status, &mut out);
                    return out;
                }
                None => {
                    if let Some((name, id)) = self.pending.take() {
                        self.result(&name, &id, status, &mut out);
                        return out;
                    }
                }
            }
        } else if let Some((name, id, "")) = described(body) {
            self.pending = Some((name.to_string(), id.to_string()));
            return out;
        }
        text(&mut out);
        out
    }

    fn finish(&mut self) -> Vec<TestEvent> {
        let mut out = Vec::new();
        self.flush(&mut out);
        out
    }
}

/// `path.py:LINE: ...`, pytest's place of a traceback's entry.
fn pytest_place(line: &str) -> Option<Location> {
    let at = line.find(".py:")?;
    let path = &line[..at + 3];
    let rest = &line[at + 4..];
    let digits = rest.find(':')?;
    let number: u32 = rest[..digits].parse().ok()?;
    if path.is_empty() || path.starts_with(char::is_whitespace) || path.contains("  ") {
        return None;
    }
    Some(Location {
        path: path.to_string(),
        line: number,
        column: 1,
    })
}

/// `  File "path", line N, in name`, Python's place of a traceback's
/// frame.
fn traceback_place(line: &str) -> Option<Location> {
    let rest = line.trim_start().strip_prefix("File \"")?;
    let (path, rest) = rest.split_once("\", line ")?;
    let end = rest
        .find(|c: char| !c.is_ascii_digit())
        .unwrap_or(rest.len());
    Some(Location {
        path: path.to_string(),
        line: rest[..end].parse().ok()?,
        column: 1,
    })
}

/// The part of `text` before the only `separator` outside strings and
/// brackets, and the part after it.
pub fn split_top<'a>(text: &'a str, separator: &str) -> Option<(&'a str, &'a str)> {
    let mut found = None;
    let mut depth = 0i32;
    let mut quote: Option<char> = None;
    let mut escaped = false;
    for (i, c) in text.char_indices() {
        if let Some(q) = quote {
            if escaped {
                escaped = false;
            } else if c == '\\' {
                escaped = true;
            } else if c == q {
                quote = None;
            }
            continue;
        }
        match c {
            '\'' | '"' => quote = Some(c),
            '(' | '[' | '{' => depth += 1,
            ')' | ']' | '}' => depth -= 1,
            _ if depth == 0 && text[i..].starts_with(separator) => {
                if found.is_some() {
                    return None;
                }
                found = Some(i);
            }
            _ => {}
        }
    }
    let at = found?;
    Some((&text[..at], &text[at + separator.len()..]))
}

/// The two sides of the comparison a failure's first line states, as
/// (expected, actual): pytest's `assert left == right` (pytest's diff takes
/// the right as what was expected), unittest's `first != second`
/// (`assertEqual`'s diff takes the first as the one to change from), its
/// `Lists differ: ` and kin before them, its message after ` : `. Values
/// pytest cut short (`...`) are no comparison.
pub fn sides(message: &str) -> Option<(String, String)> {
    let first = message.lines().next()?.trim();
    let first = first.strip_prefix("AssertionError: ").unwrap_or(first);
    let (expected, actual) = if let Some(rest) = first.strip_prefix("assert ") {
        let (left, right) = split_top(rest, " == ")?;
        (right, left)
    } else {
        let body = match first.split_once(" differ: ") {
            Some((kind, rest)) if !kind.contains(['\'', '"', '[', '(', '{']) => rest,
            _ => first,
        };
        let (left, right) = split_top(body, " != ")?;
        let right = split_top(right, " : ").map(|(r, _)| r).unwrap_or(right);
        (left, right)
    };
    let (expected, actual) = (expected.trim(), actual.trim());
    if expected.is_empty()
        || actual.is_empty()
        || expected.contains("...")
        || actual.contains("...")
    {
        return None;
    }
    Some((expected.to_string(), actual.to_string()))
}

/// The text of a value that is a Python string's repr (`'a\nb'`): what a
/// diff shows line by line. `None` for any other value.
pub fn unquoted(value: &str) -> Option<String> {
    let quote = value.chars().next().filter(|c| *c == '\'' || *c == '"')?;
    let inner = value.strip_prefix(quote)?.strip_suffix(quote)?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c == quote {
            // An unescaped quote: not one string.
            return None;
        }
        if c != '\\' {
            out.push(c);
            continue;
        }
        let hex = |chars: &mut std::str::Chars, n: usize| -> Option<char> {
            let digits: String = chars.by_ref().take(n).collect();
            char::from_u32(u32::from_str_radix(&digits, 16).ok()?)
        };
        match chars.next()? {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            '\\' => out.push('\\'),
            '\'' => out.push('\''),
            '"' => out.push('"'),
            'x' => out.push(hex(&mut chars, 2)?),
            'u' => out.push(hex(&mut chars, 4)?),
            'U' => out.push(hex(&mut chars, 8)?),
            _ => return None,
        }
    }
    Some(out)
}

/// Why a failed test failed, from its output in pytest's or unittest's own
/// text ([`super::DIALECT`]): the place is the traceback's first entry,
/// the test's own frame (pytest's `path.py:LINE:`, Python's `File "path",
/// line N`); the message pytest's `E` lines or the exception that ends
/// Python's traceback; the comparison its first line states ([`sides`]).
pub fn failure(output: &str, note: Option<&str>) -> Option<Failure> {
    let lines: Vec<&str> = output.lines().collect();
    let location = lines
        .iter()
        .find_map(|l| pytest_place(l).or_else(|| traceback_place(l)));
    // pytest's `E   ` lines, their common indentation taken off.
    let e_lines: Vec<&str> = lines
        .iter()
        .skip_while(|l| !(l.starts_with("E ") || **l == "E"))
        .take_while(|l| l.starts_with("E ") || **l == "E")
        .map(|l| &l[1..])
        .collect();
    let message = if !e_lines.is_empty() {
        let indent = e_lines
            .iter()
            .filter(|l| !l.trim().is_empty())
            .map(|l| l.len() - l.trim_start().len())
            .min()
            .unwrap_or(0);
        e_lines
            .iter()
            .map(|l| l.get(indent..).unwrap_or("").trim_end())
            .collect::<Vec<_>>()
            .join("\n")
            .trim()
            .to_string()
    } else if let Some(last) = lines.iter().rposition(|l| traceback_place(l).is_some()) {
        // The frame's source and markers are indented; the exception is not.
        lines[last + 1..]
            .iter()
            .skip_while(|l| l.starts_with("    ") || l.trim().is_empty())
            .take_while(|l| !l.starts_with("Stdout:") && !l.starts_with("Stderr:"))
            .copied()
            .collect::<Vec<_>>()
            .join("\n")
            .trim_end()
            .to_string()
    } else {
        note.map(str::to_string)
            .or_else(|| {
                lines
                    .iter()
                    .find(|l| !l.trim().is_empty())
                    .map(|l| l.trim().to_string())
            })
            .unwrap_or_default()
    };
    if message.is_empty() && location.is_none() {
        return None;
    }
    let comparison = sides(&message).map(|(expected, actual)| Comparison {
        kind: Assertion::Eq,
        left: expected,
        right: actual,
        message: None,
    });
    Some(Failure {
        location,
        message,
        comparison,
    })
}
