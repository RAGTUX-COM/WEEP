//! What a web project's checker prints, as the Problems tool takes a
//! build's findings (`weep_cargo::messages::Diagnostic`): `tsc`,
//! `vue-tsc`, `svelte-check` and `astro check`, which a `weep.web-check`
//! row runs (`weep_run::web_check`, `docs/web/checkers.md`). The forms, each
//! as the real tool prints it (`tests/checkers/`):
//!
//! ```text
//! src/a.ts(1,14): error TS2322: Type 'number' is not …        tsc, vue-tsc --pretty false
//!   Types of parameters 'a' and 'a' are incompatible.         (the message goes on, indented)
//! src/a.ts:1:14 - error TS2322: Type 'number' is not …        tsc --pretty
//! src/pages/index.astro:4:7 - error ts(2322): Type …          astro check, coloured
//! 1798359707952 {"type":"ERROR","filename":"src/App.svelte",…}  svelte-check, machine-verbose
//! 1798359705308 ERROR "src/App.svelte" 3:7 "Type 'string' …"  svelte-check, machine
//! ```
//!
//! A file is relative to the folder the checker runs in. The code says who
//! reports it first (`ts::2322`, `svelte::css_unused_selector`:
//! [`SOURCES`], the words the servers use for the same findings). A line
//! that names no file (`error TS18003: No inputs were found …`) is left to
//! the run tab, as is every other line.

use serde_json::Value;
use std::path::{Path, PathBuf};
use weep_cargo::messages::{strip_ansi, Diagnostic, Level, Span};

/// Who the Problems tool says reported a finding: the first part of its
/// code.
pub const SOURCES: [&str; 2] = ["ts", "svelte"];

/// Whether a step's program is itself a checker whose lines are read (a
/// `command` row that names it).
pub fn reads(program: &str) -> bool {
    let name = program.rsplit(['/', '\\']).next().unwrap_or(program);
    let name = name.strip_suffix(".cmd").unwrap_or(name);
    weep_run::web_check::Checker::from_name(name).is_some()
}

/// Reads a step's lines: a finding is held until the line after its
/// message.
#[derive(Debug)]
pub struct Reader {
    cwd: PathBuf,
    held: Option<Diagnostic>,
}

impl Reader {
    /// A reader of a checker run in `cwd`.
    pub fn new(cwd: &Path) -> Reader {
        Reader {
            cwd: cwd.to_path_buf(),
            held: None,
        }
    }

    /// The findings a line ends or makes.
    pub fn feed(&mut self, line: &str) -> Vec<Diagnostic> {
        let line = strip_ansi(line);
        let line = line.trim_end();
        if let Some(held) = &mut self.held {
            // The rest of a message is indented under it; the text pretty
            // forms quote comes after an empty line.
            if line.starts_with("  ") {
                held.message.push('\n');
                held.message.push_str(line);
                return Vec::new();
            }
        }
        let mut out: Vec<Diagnostic> = self.held.take().into_iter().collect();
        if let Some(found) = typescript(line) {
            self.held = Some(found.diagnostic(&self.cwd));
        } else if let Some(found) = svelte(line) {
            out.push(found.diagnostic(&self.cwd));
        }
        out
    }

    /// The finding still held at the step's end.
    pub fn finish(&mut self) -> Vec<Diagnostic> {
        self.held.take().into_iter().collect()
    }
}

/// A finding as a line says it.
struct Found {
    file: String,
    /// 1-based.
    line: usize,
    column: usize,
    level: Level,
    source: &'static str,
    code: String,
    message: String,
}

impl Found {
    fn diagnostic(self, cwd: &Path) -> Diagnostic {
        let path = weep_run::web_check::lexical(&cwd.join(&self.file));
        let (line, column) = (self.line.max(1), self.column.max(1));
        Diagnostic {
            message: self.message,
            code: Some(format!("{}::{}", self.source, self.code)),
            level: self.level,
            spans: vec![Span {
                file_name: path.display().to_string(),
                byte_start: 0,
                byte_end: 0,
                line_start: line,
                line_end: line,
                column_start: column,
                column_end: column + 1,
                is_primary: true,
                text: Vec::new(),
                label: None,
                suggested_replacement: None,
                suggestion_applicability: None,
                expansion: None,
            }],
            children: Vec::new(),
            rendered: None,
        }
    }
}

/// `<file>(<line>,<column>): <level> TS<code>: <message>`, or
/// `<file>:<line>:<column> - <level> TS<code>: <message>`, the code also as
/// `ts(<code>)`.
fn typescript(line: &str) -> Option<Found> {
    // Where the place ends, and what it ends with: the first of either
    // that a level and a code follow.
    let (file, numbers, pretty, level, rest) =
        line.match_indices(['(', ':']).find_map(|(at, c)| {
            let pretty = c == ":";
            let after = &line[at + 1..];
            let between = if pretty { ':' } else { ',' };
            let numbers = after.find(|c: char| !c.is_ascii_digit() && c != between)?;
            let mark = if pretty { " - " } else { "): " };
            let said = after[numbers..].strip_prefix(mark)?;
            let (level, rest) = [("error ", Level::Error), ("warning ", Level::Warning)]
                .into_iter()
                .find_map(|(word, level)| Some((level, said.strip_prefix(word)?)))?;
            Some((&line[..at], &after[..numbers], pretty, level, rest))
        })?;
    let (row, column) = numbers.split_once(if pretty { ':' } else { ',' })?;
    let (code, message) = rest.split_once(": ")?;
    let code = code
        .strip_prefix("TS")
        .or_else(|| code.strip_prefix("ts(").and_then(|c| c.strip_suffix(')')))?;
    if file.is_empty() || code.is_empty() || !code.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    Some(Found {
        file: file.to_string(),
        line: row.parse().ok()?,
        column: column.parse().ok()?,
        level,
        source: "ts",
        code: code.to_string(),
        message: message.to_string(),
    })
}

/// svelte-check's two machine forms, after their time.
fn svelte(line: &str) -> Option<Found> {
    let (time, rest) = line.split_once(' ')?;
    if time.is_empty() || !time.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    let level = |word: &str| match word {
        "ERROR" => Some(Level::Error),
        "WARNING" => Some(Level::Warning),
        _ => None,
    };
    if rest.starts_with('{') {
        let v: Value = serde_json::from_str(rest).ok()?;
        let text = |key: &str| v.get(key).and_then(Value::as_str);
        // 0-based here.
        let start = |key: &str| Some(v.get("start")?.get(key)?.as_u64()? as usize + 1);
        let code = match v.get("code") {
            Some(Value::String(code)) => code.clone(),
            Some(Value::Number(code)) => code.to_string(),
            _ => String::new(),
        };
        return Some(Found {
            file: text("filename")?.to_string(),
            line: start("line")?,
            column: start("character")?,
            level: level(text("type")?)?,
            // TypeScript's codes are numbers; those of a plain script name
            // no source.
            source: if v.get("code").is_some_and(Value::is_number) {
                "ts"
            } else {
                "svelte"
            },
            code,
            message: text("message")?.to_string(),
        });
    }
    let (word, rest) = rest.split_once(' ')?;
    let level = level(word)?;
    let mut strings = serde_json::Deserializer::from_str(rest).into_iter::<String>();
    let file = strings.next()?.ok()?;
    let rest = rest[strings.byte_offset()..].trim_start();
    let (place, message) = rest.split_once(' ')?;
    let (row, column) = place.split_once(':')?;
    Some(Found {
        file,
        line: row.parse().ok()?,
        column: column.parse().ok()?,
        level,
        source: "svelte",
        code: String::new(),
        message: serde_json::from_str(message).ok()?,
    })
}

#[cfg(test)]
mod tests;
