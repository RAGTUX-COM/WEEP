//! F# Interactive's console (the C# and F# pack's rung 6, `docs/csharp.md`,
//! "Rung 6: F# Interactive, EF, packages, the fix's preview"): the SDK's
//! `dotnet fsi` as it is, on its pipes, with a sentinel after each entry
//! ([`crate::sentinel`]); and the console's reading of F# text (no parser:
//! F#'s lexical rules for brackets, strings and comments, and its offside
//! rule's simplest form).
//!
//! What F# Interactive does on pipes (seen on F# Interactive 15.2.404, SDK
//! 10.0.404): it reads an entry up to `;;`, prints `> ` before each read
//! (after a blank line when the entry printed something), the values and
//! types it bound (`val x: int = 3`) on the standard output, a compiler
//! error or an exception's trace on the standard error ("Stopped due to
//! error" after an exception), and on SIGINT stops the running entry with
//! "- Interrupt" on the standard error and reads on (code in a loop at
//! once; a blocking call, a sleep or a read, is let end first, the rest of
//! the entry then not run). `let _ = ...` prints
//! nothing of its own, so the sentinel is one.
//!
//! - [`spec`]: the process, `dotnet fsi --nologo --readline-` in the
//!   workspace's root under WEEP's .NET environment.
//! - [`needs_more`]: whether Enter runs the entry: an entry ending in `;;`
//!   runs; one inside brackets, a string or a comment goes on; a line
//!   ending in `=`, `->`, `<-`, an operator or a word that opens a block
//!   (`then`, `do`, `with`, ...) goes on; an entry of several lines goes on
//!   until a blank line (the offside rule leaves no other end).
//! - [`next_indent`]: the last line's indent, one level (four spaces) more
//!   after a line that opens a block.
//! - [`statement_at`]: the line at the caret for "send line" (Rider's form:
//!   the line alone, live probe), with the lines indented under it when it
//!   opens a block, and the attributes above it.
//! - [`located`]: an entry sent from a file, preceded by a line directive
//!   so that F# Interactive's errors name the file's own lines.

use crate::frame::Status;
use crate::sentinel::Sentinel;
use crate::session::{Protocol, Spec};
use std::path::Path;

/// The host the toolchain resolves (the .NET SDK's kind, its chosen
/// install), as every .NET process of the pack starts.
pub const PROGRAM: &str = "dotnet";

/// `dotnet fsi`'s arguments: no banner (the ready frame says the version),
/// no line editing of its own (it reads a pipe).
pub const ARGS: &[&str] = &["fsi", "--nologo", "--readline-"];

/// The done frame on both streams. `let _ =` binds nothing and prints
/// nothing of F# Interactive's own.
const SENTINEL: &str =
    "let _ = eprintf \"\\000\\027WEEP:d:0\\n\"; printf \"\\000\\027WEEP:d:0\\n\";;\n";

/// F# Interactive's sentinel protocol.
pub static FSI: Sentinel = Sentinel {
    prelude: "let _ = (let t = sprintf \"F# Interactive %s (.NET %s)\" (string (System.Reflection.Assembly.GetEntryAssembly().GetName().Version)) (string System.Environment.Version) in printf \"\\000\\027WEEP:r:%d\\n%s\" (System.Text.Encoding.UTF8.GetByteCount t) t);;\n",
    entry,
    prompt: "> ",
    status,
};

/// The process in `root` with `env` over the toolchain's (WEEP's .NET
/// environment, which the caller gives: `weep_toolchain::environment_of_at`).
pub fn spec(root: &Path, env: Vec<(String, String)>) -> Spec {
    Spec {
        program: PROGRAM.into(),
        args: ARGS.iter().map(|a| a.to_string()).collect(),
        cwd: root.to_path_buf(),
        env,
        protocol: Protocol::Sentinel(&FSI),
    }
}

/// An entry as F# Interactive reads it: the text, `;;` unless it ends in
/// one, then the sentinel.
pub fn entry(source: &str) -> String {
    let body = source.trim_end();
    let mut out = String::with_capacity(body.len() + SENTINEL.len() + 4);
    out.push_str(body);
    if !body.ends_with(";;") {
        out.push_str("\n;;");
    }
    out.push('\n');
    out.push_str(SENTINEL);
    out
}

/// How a run ended, from its error output: F# Interactive's "- Interrupt"
/// on Ctrl+C, a compiler error (`error FS`) or an exception ("Stopped due
/// to error"); else it went well (a warning alone included).
pub fn status(errors: &str) -> Status {
    if errors.lines().any(|l| l.trim() == "- Interrupt") {
        Status::Interrupted
    } else if errors.contains("Stopped due to error") || errors.contains(": error FS") {
        Status::Error
    } else {
        Status::Ok
    }
}

/// `code` from line `line` (0-based) of `file`, preceded by F#'s line
/// directive, so that its errors name the file and its lines.
pub fn located(code: &str, file: &Path, line: usize) -> String {
    let path = file.display().to_string().replace('"', "\"\"");
    format!("# {} @\"{path}\"\n{code}", line + 1)
}

/// Where each line ends, lexically.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
struct LineEnd {
    /// Open brackets at the line's end.
    depth: i32,
    /// Inside a string or a block comment at the line's end.
    open: bool,
    /// The line starts inside brackets, a string or a comment.
    inside: bool,
    /// The line has code (not blank, not a comment alone).
    code: bool,
    /// Inside a string at the line's end (not a comment).
    in_string: bool,
}

/// F#'s lexical state through `text`, a [`LineEnd`] per line, with each
/// line's code (strings blanked, comments taken out) for its last token.
fn scan(text: &str) -> (Vec<LineEnd>, Vec<String>) {
    #[derive(Clone, Copy, PartialEq)]
    enum In {
        Code,
        Str,
        Verbatim,
        Triple,
    }
    let mut ends = Vec::new();
    let mut codes = Vec::new();
    let mut depth: i32 = 0;
    let mut state = In::Code;
    let mut comment = 0usize;
    for line in text.split('\n') {
        let line = line.strip_suffix('\r').unwrap_or(line);
        let inside = depth > 0 || state != In::Code || comment > 0;
        let chars: Vec<char> = line.chars().collect();
        let mut code = String::new();
        let mut i = 0;
        while i < chars.len() {
            let c = chars[i];
            let next = chars.get(i + 1).copied();
            if comment > 0 {
                if c == '*' && next == Some(')') {
                    comment -= 1;
                    i += 2;
                } else if c == '(' && next == Some('*') && chars.get(i + 2) != Some(&')') {
                    comment += 1;
                    i += 2;
                } else {
                    i += 1;
                }
                continue;
            }
            match state {
                In::Str => {
                    if c == '\\' {
                        i += 2;
                        continue;
                    }
                    if c == '"' {
                        state = In::Code;
                        code.push('"');
                    }
                    i += 1;
                    continue;
                }
                In::Verbatim => {
                    if c == '"' && next == Some('"') {
                        i += 2;
                        continue;
                    }
                    if c == '"' {
                        state = In::Code;
                        code.push('"');
                    }
                    i += 1;
                    continue;
                }
                In::Triple => {
                    if c == '"' && next == Some('"') && chars.get(i + 2) == Some(&'"') {
                        state = In::Code;
                        code.push('"');
                        i += 3;
                    } else {
                        i += 1;
                    }
                    continue;
                }
                In::Code => {}
            }
            match c {
                '/' if next == Some('/') => break,
                '(' if next == Some('*') && chars.get(i + 2) != Some(&')') => {
                    comment += 1;
                    i += 2;
                    continue;
                }
                '"' => {
                    code.push('"');
                    if next == Some('"') && chars.get(i + 2) == Some(&'"') {
                        state = In::Triple;
                        i += 3;
                        continue;
                    }
                    state = if i > 0 && chars[i - 1] == '@' {
                        In::Verbatim
                    } else {
                        In::Str
                    };
                }
                '\'' => {
                    // A char literal ('a', '\n'); else a type variable's
                    // quote ('T), which is code.
                    let end = if next == Some('\\') {
                        chars[i + 2..]
                            .iter()
                            .position(|&c| c == '\'')
                            .map(|p| i + 2 + p)
                    } else if chars.get(i + 2) == Some(&'\'') {
                        Some(i + 2)
                    } else {
                        None
                    };
                    match end {
                        Some(end) if end - i <= 8 => {
                            code.push_str("' '");
                            i = end + 1;
                            continue;
                        }
                        _ => code.push(c),
                    }
                }
                '(' | '[' | '{' => {
                    depth += 1;
                    code.push(c);
                }
                ')' | ']' | '}' => {
                    depth -= 1;
                    code.push(c);
                }
                _ => code.push(c),
            }
            i += 1;
        }
        // A regular string runs on past its line in F# too.
        ends.push(LineEnd {
            depth,
            open: state != In::Code || comment > 0,
            inside,
            code: !code.trim().is_empty(),
            in_string: state != In::Code,
        });
        codes.push(code);
    }
    (ends, codes)
}

/// The words after which a line opens a block (the indenter's list,
/// `weep_syntax::indent`'s for F#).
const OPENERS: &[&str] = &[
    "then",
    "else",
    "do",
    "with",
    "try",
    "finally",
    "function",
    "begin",
    "lazy",
    "of",
    "in",
    "class",
    "struct",
    "interface",
    "sig",
];

/// The operators after which a line goes on.
const CONTINUING: &[&str] = &[
    "=", "->", "<-", "|>", "<|", ">>", "<<", "||>", "&&", "||", "::", "+", "-", "*", "/", "@", "^",
    ",", "|",
];

/// Whether a line's code (strings blanked) ends where the next line
/// continues it or opens its block.
fn opens(code: &str) -> bool {
    let code = code.trim_end();
    if code.is_empty() {
        return false;
    }
    if CONTINUING.iter().any(|op| {
        code.strip_suffix(op).is_some_and(|before| {
            // `->` is not `-`'s, `<-` not `-`'s, `|>` not `>`'s: the
            // character before the operator must not extend it.
            !before.ends_with([
                '-', '<', '>', '|', '=', '&', ':', '+', '*', '/', '@', '^', '!', '%', '.',
            ])
        })
    }) {
        return true;
    }
    let word: String = code
        .chars()
        .rev()
        .take_while(|c| c.is_alphanumeric() || *c == '_' || *c == '\'')
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect();
    OPENERS.contains(&word.as_str())
}

fn indent_of(line: &str) -> usize {
    line.chars().take_while(|c| *c == ' ' || *c == '\t').count()
}

/// Whether the entry `text` (the lines typed so far) needs another line
/// before it runs. A syntax error needs none: F# Interactive says it.
pub fn needs_more(text: &str) -> bool {
    if text.trim().is_empty() {
        return false;
    }
    if text.trim_end().ends_with(";;") {
        return false;
    }
    let (ends, codes) = scan(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let last = ends[ends.len() - 1];
    if last.open || last.depth > 0 {
        return true;
    }
    let Some(ix) = lines.iter().rposition(|l| !l.trim().is_empty()) else {
        return false;
    };
    if ix + 1 == lines.len() && ends[ix].code && opens(&codes[ix]) {
        return true;
    }
    // Several lines: the offside rule ends the entry at a blank line only.
    lines.len() > 1 && !lines[lines.len() - 1].trim().is_empty()
}

/// The indent of the line Enter opens after `text`: the last line's that
/// is not blank, one level (four spaces, an estimate as Python's) more
/// after a line that opens a block.
pub fn next_indent(text: &str) -> String {
    let (ends, codes) = scan(text);
    let lines: Vec<&str> = text.split('\n').collect();
    let Some(ix) = lines.iter().rposition(|l| !l.trim().is_empty()) else {
        return String::new();
    };
    let indent: String = lines[ix]
        .chars()
        .take_while(|c| *c == ' ' || *c == '\t')
        .collect();
    if ends[ix].code && !ends[ix].open && ends[ix].depth <= 0 && opens(&codes[ix]) {
        format!("{indent}    ")
    } else {
        indent
    }
}

/// The first line of what "send line" sends from each line of `text`, by
/// [`statement_at`]'s rule, in one pass.
pub fn statement_starts(text: &str) -> Vec<Option<usize>> {
    starts(&text.split('\n').collect::<Vec<_>>(), &scan(text).0)
}

/// A line's start is the line its brackets, string or comment opened on, or
/// the attribute lines right above that one; `None` where there is no code.
fn starts(lines: &[&str], ends: &[LineEnd]) -> Vec<Option<usize>> {
    let mut out = Vec::with_capacity(lines.len());
    // The first line of the run of attribute lines that ends above `i`,
    // with their indent.
    let mut attributes: Option<(usize, usize)> = None;
    let mut open = None;
    for (i, line) in lines.iter().enumerate() {
        let indent = indent_of(line);
        let above = attributes.filter(|(_, at)| *at == indent).map(|(s, _)| s);
        if !ends[i].inside {
            let code = ends[i].code || ends[i].in_string;
            open = code.then(|| above.unwrap_or(i));
        }
        attributes = line
            .trim_start()
            .starts_with("[<")
            .then(|| (above.unwrap_or(i), indent));
        out.push(open);
    }
    out
}

/// The lines (`start..end`, 0-based) "send line" sends from `line` of
/// `text`: the line, the lines that continue it (inside brackets, a
/// string or a comment), the lines indented under it when it opens a
/// block or they are deeper than it, and the attribute lines (`[<...>]`)
/// right above it. `None` on a blank line or a comment alone.
pub fn statement_at(text: &str, line: usize) -> Option<std::ops::Range<usize>> {
    let lines: Vec<&str> = text.split('\n').collect();
    let (ends, _) = scan(text);
    let start = (*starts(&lines, &ends).get(line)?)?;
    let head = indent_of(lines[start]);
    let mut end = line.max(start);
    let mut i = end + 1;
    while i < lines.len() {
        let blank = lines[i].trim().is_empty();
        if ends[i].inside || (!blank && indent_of(lines[i]) > head) {
            end = i;
        } else if !blank {
            break;
        }
        i += 1;
    }
    Some(start..end + 1)
}

#[cfg(test)]
mod tests;
