//! What outlives a restart, as vim mode's `vim-state` does: the registers
//! (each with its value per selection) and the prompts' histories, as
//! lines of text.
//!
//! The first line is `weep-helix 1`, the format's version; a text with any
//! other first line is not read. Each line after it is one record, its
//! fields parted by single spaces, every text field escaped so it holds no
//! space or line break (`\\`, `\s`, `\n`, `\r`, `\t`, `\xHH` for the other
//! control chars, `\0` alone for an empty text):
//!
//! ```text
//! weep-helix 1
//! reg {name} {value}          a register's values in order, a line each
//! history {:|/||} {text}      oldest first, the last 100 of each prompt
//! ```
//!
//! Reading takes only lines ended by a line break (a cut-off text loses its
//! last record whole) and passes over any line it cannot read. A register
//! over [`REGISTER_LIMIT`] chars is not kept.

use crate::engine::Helix;
use std::collections::BTreeMap;

const HEADER: &str = "weep-helix 1";
const HISTORY: usize = 100;
/// The chars of one register at most (a yank of a whole large file stays
/// out of the state).
pub const REGISTER_LIMIT: usize = 1 << 20;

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
                let hex: String = chars.by_ref().take(2).collect();
                out.push(char::from_u32(u32::from_str_radix(&hex, 16).ok()?)?);
            }
            _ => return None,
        }
    }
    Some(out)
}

/// A char as a field: itself, or escaped where it would part the line.
fn name(c: char) -> String {
    escape(&c.to_string())
}

fn name_of(field: &str) -> Option<char> {
    let text = unescape(field)?;
    let mut chars = text.chars();
    match (chars.next(), chars.next()) {
        (Some(c), None) => Some(c),
        _ => None,
    }
}

impl Helix {
    /// The state as text: the same state gives the same text.
    pub fn persist(&self) -> String {
        let mut out = String::from(HEADER);
        out.push('\n');
        let registers: BTreeMap<char, &Vec<String>> =
            self.registers.iter().map(|(k, v)| (*k, v)).collect();
        for (reg, values) in registers {
            let size: usize = values.iter().map(String::len).sum();
            if values.is_empty() || size > REGISTER_LIMIT {
                continue;
            }
            for value in values {
                out.push_str(&format!("reg {} {}\n", name(reg), escape(value)));
            }
        }
        let histories: BTreeMap<char, &Vec<String>> =
            self.history.iter().map(|(k, v)| (*k, v)).collect();
        for (kind, list) in histories {
            let from = list.len().saturating_sub(HISTORY);
            for text in &list[from..] {
                out.push_str(&format!("history {} {}\n", name(kind), escape(text)));
            }
        }
        out
    }

    /// Takes the state from `text` (what [`Helix::persist`] wrote), over
    /// the registers and histories it names. False for a text of another
    /// format, which changes nothing.
    pub fn restore(&mut self, text: &str) -> bool {
        let Some(rest) = text
            .strip_prefix(HEADER)
            .and_then(|r| r.strip_prefix("\r\n").or_else(|| r.strip_prefix('\n')))
        else {
            return false;
        };
        let mut registers: BTreeMap<char, Vec<String>> = BTreeMap::new();
        let mut histories: BTreeMap<char, Vec<String>> = BTreeMap::new();
        // A last line without its line break was cut off: not a record.
        let whole = &rest[..rest.rfind('\n').map_or(0, |i| i + 1)];
        for line in whole.lines() {
            let fields: Vec<&str> = line.split(' ').collect();
            let (into, fields) = match fields.split_first() {
                Some((&"reg", f)) => (&mut registers, f),
                Some((&"history", f)) => (&mut histories, f),
                _ => continue,
            };
            let [key, value] = fields else {
                continue;
            };
            if let (Some(key), Some(value)) = (name_of(key), unescape(value)) {
                into.entry(key).or_default().push(value);
            }
        }
        for (key, values) in registers {
            self.registers.insert(key, values);
        }
        for (key, mut list) in histories {
            let from = list.len().saturating_sub(HISTORY);
            self.history.insert(key, list.split_off(from));
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_state_comes_back_as_it_was() {
        let mut hx = Helix::new();
        hx.registers
            .insert('"', vec!["one two".into(), "".into(), "a\n\tb\\".into()]);
        hx.registers.insert('a', vec!["\x01é ".into()]);
        hx.registers.insert(' ', vec!["blank's".into()]);
        hx.registers.insert('z', Vec::new());
        hx.registers
            .insert('b', vec!["x".repeat(REGISTER_LIMIT + 1)]);
        hx.history
            .insert(':', vec!["w".into(), "set scrolloff 3".into()]);
        hx.history
            .insert('/', (0..150).map(|i| format!("p{i}")).collect());
        let text = hx.persist();
        assert!(text.starts_with("weep-helix 1\n"));
        assert_eq!(text, hx.persist());
        let mut back = Helix::new();
        assert!(back.restore(&text));
        assert_eq!(back.register('"'), hx.register('"'));
        assert_eq!(back.register('a'), hx.register('a'));
        assert_eq!(back.register(' '), hx.register(' '));
        assert_eq!(back.register('z'), None);
        assert_eq!(back.register('b'), None, "too large to keep");
        assert_eq!(back.history[&':'], hx.history[&':']);
        assert_eq!(back.history[&'/'].len(), 100);
        assert_eq!(back.history[&'/'][99], "p149");
        assert_eq!(
            back.persist(),
            text.replace(&format!("history / p{}\n", 49), "")
        );
    }

    #[test]
    fn a_text_of_another_format_or_cut_off_is_passed_over() {
        let mut hx = Helix::new();
        assert!(!hx.restore(""));
        assert!(!hx.restore("weep-vim 1\nreg a c x\n"));
        assert!(!hx.restore("weep-helix 2\nreg a x\n"));
        assert_eq!(hx.persist(), "weep-helix 1\n");
        // A line it cannot read, and a last record with no line break.
        assert!(hx.restore("weep-helix 1\nnope\nreg a\nreg ab x\nreg a \\q\nreg a one\nreg a tw"));
        assert_eq!(hx.register('a'), Some(&["one".to_string()][..]));
        assert_eq!(hx.persist(), "weep-helix 1\nreg a one\n");
    }
}
