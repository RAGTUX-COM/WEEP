//! Python's console: its driver, the command that starts it, and the
//! console's reading of Python text (no parser: Python's lexical rules for
//! brackets, strings, comments and the line continuation are enough).
//!
//! - [`needs_more`]: whether Enter runs the entry or opens another line,
//!   the interactive interpreter's rule: a line ending inside brackets, a
//!   triple-quoted string or after a `\` goes on; an entry with a block
//!   (a line ending in `:` outside brackets, or a decorator) goes on until
//!   a blank line. Tested against `codeop.compile_command`, which is the
//!   interpreter's own rule, on a real `python3`.
//! - [`next_indent`]: the indent of the line Enter opens (an estimate:
//!   the last line's, one level more after a `:`).
//! - [`statement_at`]: the lines of the statement at a line of a file, for
//!   sending it when nothing is selected: the logical line (its
//!   brackets, strings and continuations), with a block head's body and a
//!   decorator's definition.
//! - [`statement_starts`]: the first line of the statement at every line,
//!   in one pass, for the caret's move after a send.
//! - [`dedent`]: a selection's common indent taken off, as
//!   `textwrap.dedent` does, so a method's body runs at the top level.

use crate::session::{Protocol, Spec};
use std::path::Path;

/// WEEP's driver, run with `-c` (nothing is written to disk).
pub const DRIVER: &str = include_str!("python/weep_console.py");

/// The program: the bare `python` the toolchain resolves to the
/// workspace's chosen interpreter (its environment's `python`, its folder
/// first on `PATH`, `VIRTUAL_ENV` set), as every Python process of the
/// pack starts.
pub const PROGRAM: &str = "python";

/// The console's process in `root` (the workspace's root folder), with
/// `env` over the toolchain's (`PYTHONPATH` as runs get it). `-u` keeps
/// the pipes unbuffered; `PYTHONIOENCODING` makes the process's own
/// streams UTF-8 whatever the locale.
pub fn spec(root: &Path, env: Vec<(String, String)>) -> Spec {
    let mut env = env;
    env.push(("PYTHONIOENCODING".into(), "utf-8".into()));
    env.push(("PYTHONUNBUFFERED".into(), "1".into()));
    Spec {
        program: PROGRAM.into(),
        args: vec!["-u".into(), "-c".into(), DRIVER.into()],
        cwd: root.to_path_buf(),
        env,
        protocol: Protocol::Driver,
    }
}

/// Where each physical line ends, lexically.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LineEnd {
    /// Open brackets at the line's end (negative: more closed than opened).
    depth: i32,
    /// Inside a triple-quoted string at the line's end.
    in_triple: bool,
    /// The line ends in `\` outside a string.
    continued: bool,
    /// The last character that is not blank or a comment, outside a
    /// string; `None` for a blank line or one inside a string throughout.
    last: Option<char>,
    /// The line's first character that is not blank, outside a string.
    first: Option<char>,
    /// Whether the line starts inside brackets, a string or a continuation
    /// (it continues a logical line).
    inside: bool,
    /// The line starts a compound statement (`if`, `def`, ...): even with
    /// its body on the same line it is a block, which a blank line ends.
    head: bool,
}

/// The words a compound statement starts with (`match` and `case` end
/// their heads in `:` and are found by it).
const COMPOUND: &[&str] = &[
    "if", "elif", "else", "for", "while", "def", "class", "with", "try", "except", "finally",
    "async",
];

/// Python's lexical state through `text`, a [`LineEnd`] per physical line.
fn scan(text: &str) -> Vec<LineEnd> {
    let mut ends = Vec::new();
    let mut depth: i32 = 0;
    // The open string's quote and whether it is triple.
    let mut string: Option<(char, bool)> = None;
    let mut continued = false;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let inside = depth > 0 || string.is_some() || continued;
        continued = false;
        let mut end = LineEnd {
            inside,
            ..LineEnd::default()
        };
        if !inside {
            let word = line
                .trim_start()
                .split(|c: char| !(c.is_alphanumeric() || c == '_'))
                .next()
                .unwrap_or("");
            end.head = COMPOUND.contains(&word);
        }
        let chars: Vec<char> = line.chars().collect();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            if let Some((q, triple)) = string {
                if c == '\\' {
                    // At the line's end a short string goes on to the next.
                    if i + 1 == chars.len() && !triple {
                        continued = true;
                    }
                    i += 2;
                    continue;
                }
                if c == q {
                    if !triple {
                        string = None;
                    } else if chars.get(i + 1) == Some(&q) && chars.get(i + 2) == Some(&q) {
                        string = None;
                        i += 3;
                        end.last = Some(q);
                        continue;
                    }
                    if string.is_none() {
                        end.last = Some(q);
                    }
                }
                i += 1;
                continue;
            }
            match c {
                '#' => break,
                '\'' | '"' => {
                    let triple = chars.get(i + 1) == Some(&c) && chars.get(i + 2) == Some(&c);
                    string = Some((c, triple));
                    end.first.get_or_insert(c);
                    i += if triple { 3 } else { 1 };
                    continue;
                }
                '\\' if i + 1 == chars.len() => {
                    continued = true;
                    i += 1;
                    continue;
                }
                '(' | '[' | '{' => depth += 1,
                ')' | ']' | '}' => depth -= 1,
                _ => {}
            }
            if !c.is_whitespace() {
                end.first.get_or_insert(c);
                end.last = Some(c);
            }
            i += 1;
        }
        // A single-quoted string runs past its line only after a `\`.
        if matches!(string, Some((_, false))) && !continued {
            string = None;
        }
        end.depth = depth;
        end.in_triple = string.is_some();
        end.continued = continued;
        ends.push(end);
    }
    ends
}

/// Whether the entry `text` (the lines typed so far) needs another line
/// before it runs. A syntax error needs none: the interpreter says it.
pub fn needs_more(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    let ends = scan(text);
    let Some(last) = ends.last() else {
        return false;
    };
    if last.in_triple || last.continued || last.depth > 0 {
        return true;
    }
    // A block: a logical line ending in `:` outside brackets, or a
    // decorator; it ends at a blank line.
    let block = ends
        .iter()
        .any(|e| e.depth <= 0 && !e.in_triple && !e.continued && e.last == Some(':'))
        || ends
            .iter()
            .any(|e| e.head || (!e.inside && e.first == Some('@')));
    if !block {
        return false;
    }
    let last_line = text.rsplit('\n').next().unwrap_or("");
    !(ends.len() > 1 && last_line.trim().is_empty())
}

/// The indent of the line Enter opens after `text`: the last line's that
/// is not blank, one level (four spaces, estimate) more when it ends a
/// block's head.
pub fn next_indent(text: &str) -> String {
    let ends = scan(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(ix) = lines.iter().rposition(|l| !l.trim().is_empty()) else {
        return String::new();
    };
    // The indent of the logical line's first physical line.
    let mut start = ix;
    while start > 0 && ends[start].inside {
        start -= 1;
    }
    let indent: String = lines[start]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    let end = ends[ix];
    if end.depth <= 0 && !end.in_triple && !end.continued && end.last == Some(':') {
        format!("{indent}    ")
    } else {
        indent
    }
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

/// The first line of the statement at each line of `text`, by
/// [`statement_at`]'s rule, in one pass.
pub fn statement_starts(text: &str) -> Vec<Option<usize>> {
    starts(&text.split('\n').collect::<Vec<_>>(), &scan(text))
}

/// A line's statement starts at its logical line's first line, or at the
/// decorators right above it, which belong to the definition; `None` for a
/// blank line or a comment.
fn starts(lines: &[&str], ends: &[LineEnd]) -> Vec<Option<usize>> {
    let mut out: Vec<Option<usize>> = Vec::with_capacity(lines.len());
    // The statement the lines that go on belong to, and its indent.
    let mut open = 0;
    let mut indent = 0;
    for (i, line) in lines.iter().enumerate() {
        if !ends[i].inside {
            let text = line.trim();
            if text.is_empty() || text.starts_with('#') {
                // A comment or a blank line starts nothing, and nothing
                // goes on from it.
                open = i;
                indent = indent_of(line);
                out.push(None);
                continue;
            }
            let decorated = i > 0
                && ends[i - 1].first == Some('@')
                && !ends[i - 1].inside
                && indent == indent_of(line);
            indent = indent_of(line);
            if !decorated {
                open = i;
            }
        }
        out.push(Some(open));
    }
    out
}

/// The lines (`start..end`, 0-based) of the statement at `line` in
/// `text`: its logical line, a block head's body (the lines after it
/// indented deeper, blank lines inside it), a decorator's definition;
/// from a line inside a block's body, that line's own statement. `None`
/// on a blank line or a comment.
pub fn statement_at(text: &str, line: usize) -> Option<std::ops::Range<usize>> {
    let lines: Vec<&str> = text.split('\n').collect();
    let ends = scan(text);
    let start = (*starts(&lines, &ends).get(line)?)?;
    let blank = |i: usize| {
        let t = lines[i].trim();
        t.is_empty() || (t.starts_with('#') && !ends[i].inside)
    };
    let mut end = start;
    // To the logical line's end; through a decorator's run to the definition.
    loop {
        while end + 1 < lines.len()
            && (ends[end].depth > 0 || ends[end].in_triple || ends[end].continued)
        {
            end += 1;
        }
        if ends[end].first == Some('@') && !ends[end].inside && end + 1 < lines.len() {
            end += 1;
            continue;
        }
        break;
    }
    if ends[end].last == Some(':') && ends[end].depth <= 0 {
        let head = indent_of(lines[start]);
        let mut i = end + 1;
        let mut body_end = end;
        while i < lines.len() {
            if ends[i].inside || blank(i) || indent_of(lines[i]) > head {
                if !blank(i) || ends[i].inside {
                    body_end = i;
                }
                i += 1;
                continue;
            }
            // `elif`, `else`, `except`, `finally`, `case` at the head's indent
            // go on the same statement.
            let word = lines[i].trim_start();
            let follows = ["elif", "else", "except", "finally"].iter().any(|w| {
                word.strip_prefix(w)
                    .is_some_and(|r| r.starts_with([':', ' ', '(']))
            });
            if indent_of(lines[i]) == head && follows {
                body_end = i;
                i += 1;
                continue;
            }
            break;
        }
        end = body_end;
    }
    Some(start..end + 1)
}

/// `text` with the indent its lines share taken off (the common
/// [`crate::dedent`]).
pub fn dedent(text: &str) -> String {
    crate::dedent(text)
}

#[cfg(test)]
mod tests;
