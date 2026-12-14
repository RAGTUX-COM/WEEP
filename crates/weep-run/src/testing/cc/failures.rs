//! Why a C or C++ test failed, as its framework prints it: the failed
//! assertion's file and line and, for an equality, the two values.
//!
//! GoogleTest 1.17 prints a failure as `path:12: Failure` (MSVC builds:
//! `path(12): error: ...`, the message on the same line) followed by the
//! message, and in its JSON report as `path:12` followed by the message:
//!
//! ```text
//! /w/unit.cpp:6: Failure
//! Expected equality of these values:
//!   add(1, 1)
//!     Which is: 2
//!   3
//! ```
//!
//! Catch2 3's console reporter prints `path:8: FAILED:` (`path(8): FAILED:`
//! on MSVC), the assertion as written, and `with expansion:` before the
//! values; its XML reporter gives the same as attributes and elements
//! (`super::catch2`).
//!
//! Which side is which: both frameworks word an equality without naming
//! an expected value, and their own documentation writes the computed
//! value first (`EXPECT_EQ(Factorial(1), 1)`, `REQUIRE(Factorial(1) ==
//! 1)`). So the first value is taken as the actual one and the second as
//! the expected one, the IDEs' `expected` on the left (a convention, an
//! estimate of what most tests mean). GoogleTest's `Value of: / Actual: /
//! Expected:` names its sides itself.

use super::super::failure::{Assertion, Comparison, Failure, Location};

/// What a comparison's two sides are called.
pub const SIDES: (&str, &str) = ("expected", "actual");

/// A line that starts with a place: `path:12: rest` or MSVC's
/// `path(12): rest`. The path may hold colons itself (`C:\w\unit.cpp`).
pub fn place_prefix(line: &str) -> Option<(Location, &str)> {
    let bytes = line.as_bytes();
    for (i, b) in bytes.iter().enumerate() {
        let (open, close) = match b {
            b':' => (i, b':'),
            b'(' => (i, b')'),
            _ => continue,
        };
        if open == 0 {
            continue;
        }
        let digits = bytes[open + 1..]
            .iter()
            .take_while(|d| d.is_ascii_digit())
            .count();
        if digits == 0 {
            continue;
        }
        let after = open + 1 + digits;
        let rest = match (close, bytes.get(after)) {
            (b':', Some(b':')) => &line[after + 1..],
            (b')', Some(b')')) if bytes.get(after + 1) == Some(&b':') => &line[after + 2..],
            _ => continue,
        };
        let number = line[open + 1..after].parse().ok()?;
        let location = Location {
            path: line[..open].to_string(),
            line: number,
            column: 1,
        };
        return Some((location, rest.strip_prefix(' ').unwrap_or(rest)));
    }
    None
}

/// GoogleTest's JSON report's `failure` text: `path:12` (or `path(12)`)
/// on its first line, the message after.
pub fn gtest_report_failure(text: &str) -> Failure {
    let (first, message) = text.split_once('\n').unwrap_or((text, ""));
    let location = place_prefix(&format!("{first}:"))
        .filter(|(_, rest)| rest.is_empty())
        .map(|(l, _)| l);
    let (location, message) = match location {
        Some(location) => (Some(location), message),
        None => (None, text),
    };
    let message = message.trim_end().to_string();
    Failure {
        comparison: gtest_comparison(&message),
        location,
        message,
    }
}

/// The two sides of a GoogleTest failure's message, where it reads
/// cleanly: `Expected equality of these values:` (with their `Which is:`
/// values), `Value of: / Actual: / Expected:`, and `Expected: (a) != (b),
/// actual: x vs y`.
pub fn gtest_comparison(message: &str) -> Option<Comparison> {
    let mut lines = message.lines();
    let head = lines.next()?.trim_end();
    if head == "Expected equality of these values:" {
        // Each value: its expression on a line indented by two, then maybe
        // its `Which is:` (indented by four); then the user's own message.
        let mut values: Vec<(String, Option<String>)> = Vec::new();
        let mut note = Vec::new();
        for line in lines.by_ref() {
            if let Some(which) = line.strip_prefix("    Which is: ") {
                values.last_mut()?.1 = Some(which.to_string());
            } else if line.starts_with("    ") && !values.is_empty() {
                // A value printed over several lines goes on.
                let last = values.last_mut()?;
                let held = last.1.get_or_insert_with(|| last.0.clone());
                held.push('\n');
                held.push_str(line.trim_start());
            } else if let Some(expr) = line.strip_prefix("  ") {
                values.push((expr.to_string(), None));
            } else {
                if line.trim() == "With diff:" {
                    break;
                }
                if !line.trim().is_empty() {
                    note.push(line);
                }
            }
        }
        let [actual, expected] = <[(String, Option<String>); 2]>::try_from(values).ok()?;
        return Some(Comparison {
            kind: Assertion::Eq,
            left: expected.1.unwrap_or(expected.0),
            right: actual.1.unwrap_or(actual.0),
            message: (!note.is_empty()).then(|| note.join("\n")),
        });
    }
    if head.starts_with("Value of: ") {
        let actual = lines.next()?.trim().strip_prefix("Actual: ")?.to_string();
        let mut expected = None;
        let mut note = Vec::new();
        for line in lines {
            match line.strip_prefix("Expected: ") {
                Some(e) if expected.is_none() => expected = Some(e.to_string()),
                _ if !line.trim().is_empty() => note.push(line),
                _ => {}
            }
        }
        return Some(Comparison {
            kind: Assertion::Eq,
            left: expected?,
            right: actual,
            message: (!note.is_empty()).then(|| note.join("\n")),
        });
    }
    if let Some(rest) = head.strip_prefix("Expected: (") {
        if rest.contains(") != (") {
            let values = rest.rsplit_once(", actual: ")?.1;
            let (actual, other) = values.split_once(" vs ")?;
            return Some(Comparison {
                kind: Assertion::Ne,
                left: other.to_string(),
                right: actual.to_string(),
                message: None,
            });
        }
    }
    None
}

/// The two sides of a Catch2 assertion: `Original` as written and
/// `Expanded` with the values, where both hold one `==` (or `!=`).
pub fn catch2_comparison(original: &str, expanded: &str) -> Option<Comparison> {
    for (operator, kind) in [(" == ", Assertion::Eq), (" != ", Assertion::Ne)] {
        let op = operator.trim();
        if original.matches(op).count() != 1 || expanded.matches(operator).count() != 1 {
            continue;
        }
        let (actual, expected) = expanded.split_once(operator)?;
        return Some(Comparison {
            kind,
            left: expected.trim().to_string(),
            right: actual.trim().to_string(),
            message: None,
        });
    }
    None
}

/// What Catch2's console reporter prints for a failed assertion, so a
/// test's output reads the same whichever reporter ran it.
pub fn catch2_block(location: &Location, kind: &str, original: &str, expanded: &str) -> String {
    let mut out = format!("{}:{}: FAILED:\n", location.path, location.line);
    out.push_str(&format!("  {kind}( {original} )\n"));
    if !expanded.is_empty() && expanded != original {
        out.push_str(&format!("with expansion:\n  {expanded}\n"));
    }
    out
}

/// Why a test failed, from its output (`super::super::Dialect::failure`):
/// the first GoogleTest failure or Catch2 `FAILED:` block, with its place
/// and, where it reads cleanly, the two values; else the note the runner
/// gave with the result.
pub fn failure(output: &str, note: Option<&str>) -> Option<Failure> {
    let lines: Vec<&str> = output.lines().collect();
    for (i, line) in lines.iter().enumerate() {
        let Some((location, rest)) = place_prefix(line) else {
            continue;
        };
        let rest = rest.trim_end();
        let gtest = rest == "Failure";
        let msvc = rest.starts_with("error: ");
        let catch2 = rest == "FAILED:";
        if !(gtest || msvc || catch2) {
            continue;
        }
        let mut body: Vec<&str> = Vec::new();
        if msvc {
            body.push(&rest["error: ".len()..]);
        }
        for line in &lines[i + 1..] {
            if line.trim().is_empty() || line.starts_with('[') || place_prefix(line).is_some() {
                break;
            }
            body.push(line);
        }
        let message = body.join("\n");
        let comparison = if catch2 {
            let original = body.first().map(|l| catch2_written(l.trim()));
            let expanded = body
                .iter()
                .position(|l| l.trim() == "with expansion:")
                .and_then(|at| body.get(at + 1))
                .map(|l| l.trim());
            original
                .zip(expanded)
                .and_then(|(o, e)| catch2_comparison(&o, e))
        } else {
            gtest_comparison(&message)
        };
        return Some(Failure {
            location: Some(location),
            message,
            comparison,
        });
    }
    let message = note.map(str::to_string).or_else(|| {
        lines
            .iter()
            .find(|l| !l.trim().is_empty())
            .map(|l| l.to_string())
    })?;
    Some(Failure {
        location: None,
        message,
        comparison: None,
    })
}

/// `REQUIRE( a == b )` as `a == b`.
fn catch2_written(line: &str) -> String {
    match line.split_once("( ") {
        Some((macro_name, rest))
            if macro_name
                .chars()
                .all(|c| c.is_ascii_uppercase() || c == '_') =>
        {
            rest.strip_suffix(" )").unwrap_or(rest).to_string()
        }
        _ => line.to_string(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn at(path: &str, line: u32) -> Option<Location> {
        Some(Location {
            path: path.into(),
            line,
            column: 1,
        })
    }

    #[test]
    fn a_place_is_read_in_every_compilers_form() {
        let cases = [
            (
                "/w/unit.cpp:12: Failure",
                Some(("/w/unit.cpp", 12, "Failure")),
            ),
            (
                "C:\\w\\unit.cpp(12): error: Value of: b",
                Some(("C:\\w\\unit.cpp", 12, "error: Value of: b")),
            ),
            (
                "C:\\w\\unit.cpp:7: FAILED:",
                Some(("C:\\w\\unit.cpp", 7, "FAILED:")),
            ),
            ("unit.cpp(3): FAILED:", Some(("unit.cpp", 3, "FAILED:"))),
            ("a note: nothing", None),
            ("12: x", None),
            ("f(x): y", None),
        ];
        for (line, want) in cases {
            let got = place_prefix(line).map(|(l, rest)| (l.path, l.line, rest.to_string()));
            let want = want.map(|(p, n, r)| (p.to_string(), n, r.to_string()));
            assert_eq!(got, want, "{line}");
        }
    }

    #[test]
    fn gtest_words_its_comparisons_in_three_ways() {
        let eq = gtest_comparison(
            "Expected equality of these values:\n  add(1, 1)\n    Which is: 2\n  3\na note",
        )
        .unwrap();
        assert_eq!(
            (eq.kind, eq.left.as_str(), eq.right.as_str()),
            (Assertion::Eq, "3", "2")
        );
        assert_eq!(eq.message.as_deref(), Some("a note"));
        let strs =
            gtest_comparison("Expected equality of these values:\n  \"a\"\n  \"b\"").unwrap();
        assert_eq!(
            (strs.left.as_str(), strs.right.as_str()),
            ("\"b\"", "\"a\"")
        );
        let truth =
            gtest_comparison("Value of: b\n  Actual: false\nExpected: true\na note").unwrap();
        assert_eq!(
            (truth.left.as_str(), truth.right.as_str()),
            ("true", "false")
        );
        assert_eq!(truth.message.as_deref(), Some("a note"));
        let ne = gtest_comparison("Expected: (1) != (x), actual: 1 vs 1").unwrap();
        assert_eq!(
            (ne.kind, ne.left.as_str(), ne.right.as_str()),
            (Assertion::Ne, "1", "1")
        );
        assert_eq!(
            gtest_comparison("Expected: (3) < (2), actual: 3 vs 2"),
            None
        );
        assert_eq!(
            gtest_comparison("The difference between 1.0 and 2.0 is 1, which exceeds 0.5"),
            None
        );
    }

    #[test]
    fn the_reports_failure_text_has_its_place_on_the_first_line() {
        let f = gtest_report_failure(
            "/w/unit.cpp:6\nExpected equality of these values:\n  a\n    Which is: 1\n  2\n",
        );
        assert_eq!(f.location, at("/w/unit.cpp", 6));
        assert!(f.message.starts_with("Expected equality"));
        assert_eq!(f.comparison.unwrap().left, "2");
        let w = gtest_report_failure("C:\\w\\unit.cpp:6\nFailed");
        assert_eq!(w.location, at("C:\\w\\unit.cpp", 6));
        let none = gtest_report_failure("uncaught exception");
        assert_eq!(
            (none.location, none.message.as_str()),
            (None, "uncaught exception")
        );
    }

    #[test]
    fn a_tests_output_gives_its_first_failure() {
        let gtest =
            "hello\n/w/unit.cpp:6: Failure\nExpected equality of these values:\n  add(1, 1)\n    \
                     Which is: 2\n  3\n\n/w/unit.cpp:9: Failure\nother\n";
        let f = failure(gtest, None).unwrap();
        assert_eq!(f.location, at("/w/unit.cpp", 6));
        assert_eq!(f.comparison.unwrap().right, "2");
        let msvc = "C:\\w\\unit.cpp(8): error: Value of: b\n  Actual: false\nExpected: true\n";
        let f = failure(msvc, None).unwrap();
        assert_eq!(f.location, at("C:\\w\\unit.cpp", 8));
        assert_eq!(f.comparison.unwrap().left, "true");
        let catch2 = "-----\nsubs\n-----\n/w/ca.cpp:6\n.....\n\n/w/ca.cpp:8: FAILED:\n  CHECK( add(a, 1) == 3 )\n\
                      with expansion:\n  2 == 3\n\n";
        let f = failure(catch2, None).unwrap();
        assert_eq!(f.location, at("/w/ca.cpp", 8));
        let c = f.comparison.unwrap();
        assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
        let thrown = "/w/ca.cpp:24: FAILED:\ndue to unexpected exception with message:\n  boom\n";
        let f = failure(thrown, None).unwrap();
        assert_eq!((f.location, f.comparison), (at("/w/ca.cpp", 24), None));
        assert!(f.message.contains("boom"));
        let plain = failure("Segmentation fault\n", Some("SegFault")).unwrap();
        assert_eq!((plain.location, plain.message.as_str()), (None, "SegFault"));
        assert_eq!(failure("", None), None);
    }

    #[test]
    fn catch2s_two_sides_come_from_the_expansion() {
        let c = catch2_comparison("add(a, 1) == 3", "2 == 3").unwrap();
        assert_eq!((c.left.as_str(), c.right.as_str()), ("3", "2"));
        let ne = catch2_comparison("a != b", "1 != 1").unwrap();
        assert_eq!(ne.kind, Assertion::Ne);
        assert_eq!(catch2_comparison("a < b", "1 < 0"), None);
        assert_eq!(catch2_comparison("s == t", "\"a == b\" == \"c\""), None);
        assert_eq!(catch2_written("REQUIRE( 1 == 2 )"), "1 == 2");
        let block = catch2_block(&at("/w/a.cpp", 3).unwrap(), "CHECK", "a == 1", "2 == 1");
        let f = failure(&block, None).unwrap();
        assert_eq!(f.location, at("/w/a.cpp", 3));
        assert_eq!(f.comparison.unwrap().left, "1");
    }
}
