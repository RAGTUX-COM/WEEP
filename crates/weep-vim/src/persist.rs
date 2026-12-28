//! What outlives a restart (Vim's viminfo, in WEEP's own form): the
//! registers, the file marks, the histories, the last search and
//! substitute, as lines of text.
//!
//! The first line is `weep-vim 1`, the format's version; a text with any
//! other first line is not read. Each line after it is one record, its
//! fields parted by single spaces, every text field escaped so it holds no
//! space or line break (`\\`, `\s`, `\n`, `\r`, `\t`, `\xHH` for the other
//! control chars, `\0` alone for an empty text):
//!
//! ```text
//! weep-vim 1
//! reg {name} {c|l|b} {text}             "a-"z, "0-"9, "-, "", ": and "/
//! search {f|b} {e|s} {chars} {lines|-} {pattern}
//! sub {pattern|\0 for none} {replacement} {flags}
//! mark {name} {offset} {file}           a-z per file, A-Z with their file
//! history {:|/} {text}                  oldest first, the last 100 of each
//! ```
//!
//! Reading takes only lines ended by a line break (a cut-off text loses its
//! last record whole) and passes over any line it cannot read.

use crate::engine::*;
use crate::register::{RegKind, Register};
use std::collections::BTreeMap;

const HEADER: &str = "weep-vim 1";
const HISTORY: usize = 100;

fn escape(text: &str) -> String {
    if text.is_empty() {
        return "\\0".into();
    }
    let mut out = String::with_capacity(text.len());
    for c in text.chars() {
        match c {
            '\\' => out.push_str("\\\\"),
            ' ' => out.push_str("\\s"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\x7f' => out.push_str(&format!("\\x{:02x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}

fn unescape(field: &str) -> Option<String> {
    if field == "\\0" {
        return Some(String::new());
    }
    let mut out = String::with_capacity(field.len());
    let mut chars = field.chars();
    while let Some(c) = chars.next() {
        if c != '\\' {
            out.push(c);
            continue;
        }
        match chars.next()? {
            '\\' => out.push('\\'),
            's' => out.push(' '),
            'n' => out.push('\n'),
            'r' => out.push('\r'),
            't' => out.push('\t'),
            'x' => {
                let hex: String = [chars.next()?, chars.next()?].iter().collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            _ => return None,
        }
    }
    Some(out)
}

fn kind_char(kind: RegKind) -> char {
    match kind {
        RegKind::Chars => 'c',
        RegKind::Lines => 'l',
        RegKind::Block => 'b',
    }
}

/// [`Vim::persist`].
pub(crate) fn write(vim: &Vim) -> String {
    let mut out = vec![HEADER.to_string()];
    for (name, reg) in vim.registers.list() {
        if name == '.' || (reg.text.is_empty() && matches!(name, ':' | '/')) {
            continue;
        }
        out.push(format!(
            "reg {name} {} {}",
            kind_char(reg.kind),
            escape(&reg.text)
        ));
    }
    if let Some(s) = &vim.last_search {
        out.push(format!(
            "search {} {} {} {} {}",
            if s.forward { 'f' } else { 'b' },
            if s.offset.end { 'e' } else { 's' },
            s.offset.chars,
            s.offset.lines.map_or("-".to_string(), |l| l.to_string()),
            escape(&s.pattern)
        ));
    }
    if let Some(s) = &vim.last_sub {
        out.push(format!(
            "sub {} {} {}",
            escape(s.pattern.as_deref().unwrap_or("")),
            escape(&s.replacement),
            escape(&s.flags)
        ));
    }
    // Sorted, so the same state writes the same text.
    let mut marks: BTreeMap<(char, &str), usize> = BTreeMap::new();
    for (file, fm) in &vim.marks {
        if file.is_empty() {
            continue;
        }
        for (&name, &at) in &fm.marks {
            let kept = name.is_ascii_lowercase()
                || (name.is_ascii_uppercase()
                    && vim.global_marks.get(&name).is_some_and(|f| f == file));
            if kept {
                marks.insert((name, file), at);
            }
        }
    }
    for ((name, file), at) in marks {
        out.push(format!("mark {name} {at} {}", escape(file)));
    }
    for (prefix, history) in [(':', &vim.command_history), ('/', &vim.search_history)] {
        let from = history.len().saturating_sub(HISTORY);
        for h in &history[from..] {
            out.push(format!("history {prefix} {}", escape(h)));
        }
    }
    let mut text = out.join("\n");
    text.push('\n');
    text
}

/// [`Vim::restore`].
pub(crate) fn read(vim: &mut Vim, text: &str) -> bool {
    let mut lines = text
        .split_inclusive('\n')
        .filter_map(|l| l.strip_suffix('\n'))
        .map(|l| l.strip_suffix('\r').unwrap_or(l));
    if lines.next() != Some(HEADER) {
        return false;
    }
    for line in lines {
        let _ = record(vim, line);
    }
    true
}

/// One line; `None` when it cannot be read.
fn record(vim: &mut Vim, line: &str) -> Option<()> {
    let (tag, rest) = line.split_once(' ')?;
    let fields: Vec<&str> = rest.split(' ').collect();
    match (tag, fields.as_slice()) {
        ("reg", [name, kind, text]) => {
            let mut chars = name.chars();
            let name = chars.next()?;
            if chars.next().is_some()
                || !(name.is_ascii_lowercase()
                    || name.is_ascii_digit()
                    || matches!(name, '"' | '-' | ':' | '/'))
            {
                return None;
            }
            let kind = match *kind {
                "c" => RegKind::Chars,
                "l" => RegKind::Lines,
                "b" => RegKind::Block,
                _ => return None,
            };
            let text = unescape(text)?;
            vim.registers.set(
                name,
                Register {
                    kind,
                    text,
                    carets: Vec::new(),
                },
            );
        }
        ("search", [dir, end, chars, lines, pattern]) => {
            let forward = match *dir {
                "f" => true,
                "b" => false,
                _ => return None,
            };
            let end = match *end {
                "e" => true,
                "s" => false,
                _ => return None,
            };
            let lines = match *lines {
                "-" => None,
                l => Some(l.parse().ok()?),
            };
            vim.last_search = Some(LastSearch {
                pattern: unescape(pattern)?,
                forward,
                offset: SearchOffset {
                    end,
                    chars: chars.parse().ok()?,
                    lines,
                },
            });
        }
        ("sub", [pattern, replacement, flags]) => {
            let pattern = unescape(pattern)?;
            vim.last_sub = Some(LastSub {
                pattern: (!pattern.is_empty()).then_some(pattern),
                replacement: unescape(replacement)?,
                flags: unescape(flags)?,
            });
        }
        ("mark", [name, at, file]) => {
            let mut chars = name.chars();
            let name = chars.next()?;
            if chars.next().is_some() || !name.is_ascii_alphabetic() {
                return None;
            }
            let at: usize = at.parse().ok()?;
            let file = unescape(file)?;
            if file.is_empty() {
                return None;
            }
            if name.is_ascii_uppercase() {
                if let Some(old) = vim.global_marks.insert(name, file.clone()) {
                    if let Some(m) = vim.marks.get_mut(&old) {
                        m.marks.remove(&name);
                    }
                }
            }
            vim.marks.entry(file).or_default().marks.insert(name, at);
        }
        ("history", [prefix, text]) => {
            let history = match *prefix {
                ":" => &mut vim.command_history,
                "/" => &mut vim.search_history,
                _ => return None,
            };
            let text = unescape(text)?;
            if text.is_empty() {
                return None;
            }
            history.retain(|h| *h != text);
            history.push(text);
            if history.len() > 200 {
                history.remove(0);
            }
        }
        _ => return None,
    }
    Some(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_round_trip() {
        for text in [
            "",
            "a b",
            "a\\sb",
            "\n\r\t\x01\x7f",
            "\\0",
            "é \u{E002}",
            "\\",
        ] {
            let e = escape(text);
            assert!(!e.contains([' ', '\n']), "{e:?}");
            assert_eq!(unescape(&e).as_deref(), Some(text), "{e:?}");
        }
        assert_eq!(unescape("a\\"), None);
        assert_eq!(unescape("\\q"), None);
        assert_eq!(unescape("\\x4"), None);
    }
}
