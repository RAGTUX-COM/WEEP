//! Why a Go test failed, from its output as `go test -json` gives it (read
//! from real runs on Go 1.26.10, `docs/go.md`, "Rung 3: tests"):
//!
//! ```text
//!     area_test.go:21: Area(2, 3) = 6, want 7          t.Errorf, t.Fatalf: the test file's place
//! panic: assignment to entry in nil map [recovered, repanicked]
//! goroutine 6 [running]:
//! example.com/shapes/panics.TestPanics(0x39e8d74e8248?)
//!     /w/panics/p_test.go:7 +0x28                       a panic: its first frame outside the runtime
//! got:                                                 an example whose output differs
//! six
//! want:
//! seven
//!             Error Trace:    /w/geo/area_test.go:21       testify's block (as plain text)
//!             Error:          Not equal:
//!                             expected: 7
//!                             actual  : 6
//! ```
//!
//! `testing`'s own `got`/`want` messages have no fixed form, so a plain
//! `t.Errorf` gives its place and message and no two sides; an example's
//! `got:`/`want:` and testify's `expected:`/`actual  :` do.

use super::super::failure::{Assertion, Comparison, Failure, Location};

/// A `file.go:12: message` line as `testing` prints a `t.Log`, `t.Error`
/// or `t.Fatal` (indented by its depth): the place and the message.
pub fn log_line(line: &str) -> Option<(Location, String)> {
    let trimmed = line.trim_start();
    let (place, message) = trimmed.split_once(": ").or_else(|| {
        // `file.go:12:` with nothing after it (testify's first line).
        trimmed.strip_suffix(':').map(|p| (p, ""))
    })?;
    let (file, number) = place.rsplit_once(':')?;
    if !file.ends_with(".go") || file.contains(char::is_whitespace) {
        return None;
    }
    let line: u32 = number.parse().ok()?;
    Some((
        Location {
            path: file.to_string(),
            line,
            column: 1,
        },
        message.to_string(),
    ))
}

/// A file's path as a trace writes it, in the system's own form: Go writes
/// the files it compiled with `/` on every system (`C:/w/p_test.go` on
/// Windows, in a panic's frames and testify's `Error Trace`), so on
/// Windows a path with a drive letter gets `\` between its parts, as every
/// other path WEEP holds for the file has. Elsewhere as written.
fn native(path: &str) -> String {
    let drive = path.as_bytes();
    if cfg!(windows) && drive.len() > 2 && drive[0].is_ascii_alphabetic() && drive[1] == b':' {
        path.replace('/', "\\")
    } else {
        path.to_string()
    }
}

/// The first frame of a goroutine trace outside the runtime and the
/// `testing` package: `\t/w/p_test.go:7 +0x28` under its function's line.
fn trace_frame(lines: &[&str]) -> Option<Location> {
    let mut function: Option<&str> = None;
    for line in lines {
        if let Some(rest) = line.strip_prefix('\t') {
            let skip = function.is_none_or(|f| {
                f.starts_with("runtime.")
                    || f.starts_with("testing.")
                    || f.starts_with("panic(")
                    || f.starts_with("created by ")
            });
            function = None;
            if skip {
                continue;
            }
            let place = rest.split(" +0x").next().unwrap_or(rest).trim_end();
            let (path, number) = place.rsplit_once(':')?;
            return Some(Location {
                path: native(path),
                line: number.parse().ok()?,
                column: 1,
            });
        } else if !line.is_empty() && !line.starts_with("goroutine ") {
            function = Some(line);
        }
    }
    None
}

/// A panic in the output: its message lines (to the blank line or the
/// goroutine's header) and the place of its first frame in the code under
/// test.
fn panic(lines: &[&str]) -> Option<Failure> {
    let at = lines.iter().position(|l| l.starts_with("panic: "))?;
    let mut message = Vec::new();
    for line in &lines[at..] {
        if line.is_empty() || line.starts_with("goroutine ") {
            break;
        }
        message.push(*line);
    }
    Some(Failure {
        location: trace_frame(&lines[at..]),
        message: message.join("\n"),
        comparison: None,
    })
}

/// An example's `got:` and `want:` blocks.
fn example(lines: &[&str]) -> Option<Failure> {
    let got = lines.iter().position(|l| *l == "got:")?;
    let want = got + 1 + lines[got + 1..].iter().position(|l| *l == "want:")?;
    let got_text = lines[got + 1..want].join("\n");
    let want_text = lines[want + 1..].join("\n");
    Some(Failure {
        location: None,
        message: "The example's output is not the one its comment wants".into(),
        comparison: Some(Comparison {
            kind: Assertion::Eq,
            left: want_text,
            right: got_text,
            message: None,
        }),
    })
}

/// A testify block's field: `\tError Trace:\t<value>` and the lines that
/// go on with it (`\t            \t<more>`).
fn testify_field(lines: &[&str], name: &str) -> Option<Vec<String>> {
    let label = format!("{name}:");
    let at = lines.iter().position(|l| {
        l.trim_start()
            .strip_prefix(&label)
            .is_some_and(|rest| rest.starts_with([' ', '\t']) || rest.is_empty())
    })?;
    let first = lines[at].trim_start()[label.len()..]
        .trim_start_matches([' ', '\t'])
        .to_string();
    let mut out = vec![first];
    for line in &lines[at + 1..] {
        let trimmed = line.trim_start_matches([' ', '\t']);
        // A field's next line has blanks where the label was: a second
        // tab before its text, where a label's line has one.
        let lead = &line[..line.len() - trimmed.len()];
        let continued = lead.matches('\t').count() >= 2;
        if !continued {
            break;
        }
        out.push(trimmed.to_string());
    }
    Some(out)
}

/// testify's `assert`/`require` block: its first `Error Trace` place, its
/// `Error` as the message, `expected:` and `actual  :` as the two sides.
fn testify(lines: &[&str]) -> Option<Failure> {
    let trace = testify_field(lines, "Error Trace")?;
    let error = testify_field(lines, "Error").unwrap_or_default();
    let location = trace.iter().find_map(|t| {
        let (path, number) = t.trim().rsplit_once(':')?;
        Some(Location {
            path: native(path),
            line: number.parse().ok()?,
            column: 1,
        })
    });
    let side = |label: &str| {
        error
            .iter()
            .find_map(|l| l.strip_prefix(label).map(|v| v.trim().to_string()))
    };
    let comparison = match (
        side("expected:"),
        side("actual  :").or_else(|| side("actual:")),
    ) {
        (Some(expected), Some(actual)) => Some(Comparison {
            kind: Assertion::Eq,
            left: expected,
            right: actual,
            message: error.first().filter(|m| !m.is_empty()).cloned(),
        }),
        _ => None,
    };
    let message = error
        .iter()
        .take_while(|l| !l.starts_with("Diff:"))
        .cloned()
        .collect::<Vec<_>>()
        .join("\n");
    Some(Failure {
        location,
        message,
        comparison,
    })
}

/// Why a failed test failed: a panic, testify's block, an example's two
/// outputs, else its first `file.go:12: message` line (with the lines
/// that go on below it); `None` when the output says nothing of a place
/// or a message.
pub fn from_output(output: &str, message: Option<&str>) -> Option<Failure> {
    let lines: Vec<&str> = output.lines().collect();
    if let Some(failure) = panic(&lines) {
        return Some(failure);
    }
    if let Some(failure) = testify(&lines) {
        return Some(failure);
    }
    if let Some(failure) = example(&lines) {
        return Some(failure);
    }
    for (at, line) in lines.iter().enumerate() {
        let Some((location, first)) = log_line(line) else {
            continue;
        };
        let indent = line.len() - line.trim_start().len();
        let mut text = first;
        for more in &lines[at + 1..] {
            let deeper = more.len() - more.trim_start().len() > indent;
            if !deeper || log_line(more).is_some() {
                break;
            }
            text.push('\n');
            text.push_str(more.trim());
        }
        return Some(Failure {
            location: Some(location),
            message: text,
            comparison: None,
        });
    }
    message.map(|m| Failure {
        location: None,
        message: m.to_string(),
        comparison: None,
    })
}

/// The reason a skipped test gives (`t.Skip("why")`): its last `file.go:N:`
/// line's message.
pub fn skip_reason(output: &str) -> Option<String> {
    output
        .lines()
        .rev()
        .find_map(log_line)
        .map(|(_, message)| message)
        .filter(|m| !m.is_empty())
}

/// The two sides as a diff shows them: as printed, a testify string's
/// quotes taken off.
pub fn texts(comparison: &Comparison) -> (String, String) {
    let bare = |v: &str| {
        v.strip_prefix('"')
            .and_then(|s| s.strip_suffix('"'))
            .map(|s| {
                s.replace("\\n", "\n")
                    .replace("\\\"", "\"")
                    .replace("\\t", "\t")
            })
            .unwrap_or_else(|| v.to_string())
    };
    (bare(&comparison.left), bare(&comparison.right))
}
