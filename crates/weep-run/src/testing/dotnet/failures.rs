//! Why a .NET test failed: the place its stack trace gives, and the two
//! sides of an equality as each framework's message prints them (read
//! from real runs, `docs/csharp.md`, "Rung 3: tests"):
//!
//! ```text
//! xUnit 2.9.3 and xUnit v3:       NUnit 5.0.0:                       MSTest 4.5.3:
//! Assert.Equal() Failure: ...       Assert.That(b, Is.EqualTo(...))    Assertion failed. Expected ...
//! Expected: 3                       Expected: 4                        expected: 4
//! Actual:   2                       But was:  3                        actual:   3
//! ```
//!
//! MSTest before 4 printed one line, `Assert.AreEqual failed.
//! Expected:<4>. Actual:<3>.` (recalled), read too. A string side is
//! printed quoted (`"expected text"`), its text what a diff shows. The
//! place: the first frame of the stack trace with a file, `at M() in
//! /w/Tests.cs:line 9`, as .NET prints a frame with symbols.

use super::super::failure::{Assertion, Comparison, Failure, Location};

/// The labels of the expected and the actual side, each framework's.
const SIDES: [(&str, &str); 3] = [
    ("Expected:", "Actual:"),
    ("Expected:", "But was:"),
    ("expected:", "actual:"),
];

/// The two sides an assertion's message prints, and the words before
/// them as its note.
pub fn comparison(message: &str) -> Option<Comparison> {
    let lines: Vec<&str> = message.lines().collect();
    for (expected, actual) in SIDES {
        let Some(at) = lines
            .iter()
            .position(|l| l.trim_start().starts_with(expected))
        else {
            continue;
        };
        let Some(then) = lines[at + 1..]
            .iter()
            .position(|l| l.trim_start().starts_with(actual))
            .map(|i| at + 1 + i)
        else {
            continue;
        };
        let value = |line: &str, label: &str| line.trim_start()[label.len()..].trim().to_string();
        let note = lines[..at]
            .iter()
            .map(|l| l.trim())
            .filter(|l| !l.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        return Some(Comparison {
            kind: Assertion::Eq,
            left: value(lines[at], expected),
            right: value(lines[then], actual),
            message: (!note.is_empty()).then_some(note),
        });
    }
    // MSTest's older one-line form.
    let line = lines.iter().find(|l| l.contains("Expected:<"))?;
    let take = |label: &str| {
        let start = line.find(label)? + label.len();
        let end = line[start..].find(">.")? + start;
        Some(line[start..end].to_string())
    };
    Some(Comparison {
        kind: Assertion::Eq,
        left: take("Expected:<")?,
        right: take("Actual:<")?,
        message: None,
    })
}

/// The place of a stack trace's first frame with a file: `at ... in
/// <path>:line <n>`.
pub fn location(stack: &str) -> Option<Location> {
    stack.lines().find_map(|line| {
        let (_, place) = line.rsplit_once(" in ")?;
        let (path, number) = place.trim().rsplit_once(":line ")?;
        Some(Location {
            path: path.to_string(),
            line: number.trim().parse().ok()?,
            column: 1,
        })
    })
}

/// Why a test failed, from its result's message and stack trace.
pub fn failure(message: &str, stack: Option<&str>) -> Option<Failure> {
    let message = message.replace("\r\n", "\n");
    let message = message.trim_end();
    let location = stack.and_then(location);
    if message.is_empty() && location.is_none() {
        return None;
    }
    Some(Failure {
        comparison: comparison(message),
        location,
        message: message.trim_start().to_string(),
    })
}

/// The failure in a test's output where no result said it: the console
/// logger's block (`Error Message:` and `Stack Trace:`).
pub fn from_output(output: &str, message: Option<&str>) -> Option<Failure> {
    let text = match message {
        Some(m) if !m.trim().is_empty() => m,
        _ => output,
    };
    let (message, stack) = match text.split_once("Stack Trace:") {
        Some((m, s)) => (m, Some(s)),
        None => (text, None),
    };
    let message = message
        .trim()
        .strip_prefix("Error Message:")
        .unwrap_or(message.trim());
    failure(message, stack)
}

/// A C# string literal as printed by the frameworks (`"a\"b"`) as its
/// text; `None` for any other value.
pub fn unquoted(value: &str) -> Option<String> {
    let inner = value.strip_prefix('"')?.strip_suffix('"')?;
    let mut out = String::new();
    let mut chars = inner.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            '0' => out.push('\0'),
            other => out.push(other),
        }
    }
    Some(out)
}

/// The two sides as a diff shows them: strings as their text.
pub fn texts(comparison: &Comparison) -> (String, String) {
    match (unquoted(&comparison.left), unquoted(&comparison.right)) {
        (Some(left), Some(right)) => (left, right),
        _ => (comparison.left.clone(), comparison.right.clone()),
    }
}
