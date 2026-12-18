//! tpope's surround, as IdeaVim emulates it (`surround`, on by default):
//! `ys{motion}{char}`, `yss` (the row from its first non-blank), `yS` and
//! `ySS` (the text on a row of its own, one level in), `ds{char}`,
//! `cs{old}{new}`, `cS`, visual `S`. An opening bracket puts a space inside
//! each side and a closing one none, `b`, `B`, `r`, `a` stand for `)`,
//! `}`, `]`, `>`, any other punctuation is its own pair; `t` and `<` ask
//! for a tag, typed up to Enter.

use crate::engine::*;
use crate::key::Key;
use crate::motion::*;
use crate::normal::{Op, Region, Target};
use crate::object::object;
use std::ops::Range;

/// The surrounding to add: its char, and for `t` and `<` the tag typed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct With {
    pub ch: char,
    pub tag: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) enum Surround {
    /// `ys`, `yss`; `lines` for `yS`, `ySS`.
    Add {
        target: Target,
        with: With,
        lines: bool,
    },
    /// `ds`.
    Delete { ch: char },
    /// `cs`; `lines` for `cS`.
    Change { old: char, with: With, lines: bool },
    /// Visual `S`.
    Visual { with: With },
}

pub(crate) enum WithParse {
    More,
    /// Inside the tag prompt: more keys, Backspace takes one back.
    Tag,
    Bad,
    Ok(With, usize),
}

/// The surrounding at `keys`' start: a char, or `t`/`<` with the tag typed
/// after it up to Enter (a `<` typed first and a `>` last are the tag's
/// own brackets).
pub(crate) fn with_at(keys: &[Key]) -> WithParse {
    let Some(k) = keys.first() else {
        return WithParse::More;
    };
    let Some(ch) = k.plain() else {
        return WithParse::Bad;
    };
    if ch != 't' && ch != '<' {
        let with = With { ch, tag: None };
        return match pair(&with, None) {
            Some(_) => WithParse::Ok(with, 1),
            None => WithParse::Bad,
        };
    }
    let mut tag = String::new();
    for (i, k) in keys.iter().enumerate().skip(1) {
        if k.is_enter() {
            let with = With { ch, tag: Some(tag) };
            return match pair(&with, None) {
                Some(_) => WithParse::Ok(with, i + 1),
                None => WithParse::Bad,
            };
        }
        match k.plain() {
            Some(c) => tag.push(c),
            None => return WithParse::Bad,
        }
    }
    WithParse::Tag
}

/// A char `ds` and `cs` take: a bracket or its letter, `t`, a quote, any
/// punctuation.
pub(crate) fn target_char(c: char) -> bool {
    "bBra".contains(c) || c == 't' || c.is_ascii_punctuation()
}

/// The text before and after for a surrounding; `attributes`, an old tag's
/// (`cst`), kept unless the new tag was typed with its closing `>`.
pub(crate) fn pair(with: &With, attributes: Option<&str>) -> Option<(String, String)> {
    let two = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
    match with.ch {
        'b' | ')' => two("(", ")"),
        '(' => two("( ", " )"),
        'B' | '}' => two("{", "}"),
        '{' => two("{ ", " }"),
        'r' | ']' => two("[", "]"),
        '[' => two("[ ", " ]"),
        'a' | '>' => two("<", ">"),
        't' | '<' => {
            let typed = with.tag.as_deref()?;
            let typed = typed.strip_prefix('<').unwrap_or(typed);
            let keep = !typed.ends_with('>');
            let tag = typed.trim_end_matches('>');
            if tag.trim().is_empty() {
                return None;
            }
            if let Some(tag) = tag.strip_suffix('/') {
                return Some((format!("<{tag} />"), String::new()));
            }
            let attributes = if keep { attributes.unwrap_or("") } else { "" };
            let name = tag.split_whitespace().next().unwrap_or(tag);
            Some((format!("<{tag}{attributes}>"), format!("</{name}>")))
        }
        c if c.is_ascii_punctuation() => Some((c.to_string(), c.to_string())),
        _ => None,
    }
}

/// `text` between `before` and `after` on rows of their own, `indent` in
/// front of each mark and one level more in front of the text (`yS`).
fn on_own_rows(before: &str, text: &str, after: &str, indent: &str, unit: &str) -> String {
    format!(
        "{}\n{indent}{unit}{}\n{indent}{}",
        before.trim_end(),
        text.trim(),
        after.trim_start()
    )
}

/// The leading blanks of row `row`.
fn indent_of(b: &weep_text::Buffer, row: usize) -> String {
    b.line(row)
        .chars()
        .take_while(|c| is_blank_char(*c))
        .collect()
}

impl Exec<'_> {
    /// The surrounding `ch` around `at`: its whole range, what is inside
    /// it, and for a tag the opening tag's text.
    fn surrounding(
        &self,
        at: usize,
        ch: char,
        count: usize,
    ) -> Option<(Range<usize>, Range<usize>, Option<String>)> {
        let b = &*self.buf;
        let bracket = match ch {
            'b' | '(' | ')' => Some('('),
            'B' | '{' | '}' => Some('{'),
            'r' | '[' | ']' => Some('['),
            'a' | '<' | '>' => Some('<'),
            _ => None,
        };
        if let Some(open) = bracket {
            let outer = object(b, at, open, false, count)?.range;
            let inner = outer.start + 1..outer.end - 1;
            return Some((outer, inner, None));
        }
        match ch {
            't' => {
                let outer = object(b, at, 't', false, count)?.range;
                let inner = object(b, at, 't', true, count)?.range;
                let open = b.slice(outer.start..inner.start);
                Some((outer, inner, Some(open)))
            }
            '"' | '\'' | '`' => {
                let inner = object(b, at, ch, true, 1)?.range;
                Some((inner.start - 1..inner.end + 1, inner, None))
            }
            _ => {
                // Any other punctuation: the nearest pair of it on the row.
                let row = row_of(b, at);
                let start = line_start(b, row);
                let line: Vec<char> = b.line(row).chars().collect();
                let col = at - start;
                let before = |to: usize| (0..to).rev().find(|&i| line[i] == ch);
                let after = |from: usize| (from..line.len()).find(|&i| line[i] == ch);
                let (open, close) = if line.get(col) == Some(&ch) {
                    match after(col + 1) {
                        Some(close) => (col, close),
                        None => (before(col)?, col),
                    }
                } else {
                    (before(col)?, after(col)?)
                };
                Some((
                    start + open..start + close + 1,
                    start + open + 1..start + close,
                    None,
                ))
            }
        }
    }

    /// The edit that wraps `range` (charwise) in `with`.
    fn wrap_chars(
        &self,
        range: Range<usize>,
        before: &str,
        after: &str,
        lines: bool,
    ) -> (Range<usize>, String, usize) {
        let b = &*self.buf;
        let text = b.slice(range.clone());
        let new = if lines {
            let indent = indent_of(b, row_of(b, range.start));
            on_own_rows(before, &text, after, &indent, &b.indent.unit())
        } else {
            format!("{before}{text}{after}")
        };
        (range, new, 0)
    }

    /// The edit that puts `before` and `after` on rows of their own around
    /// rows `first..=last`, at the first row's indent (`lines`: the rows one
    /// level in).
    fn wrap_rows(
        &self,
        first: usize,
        last: usize,
        before: &str,
        after: &str,
        lines: bool,
    ) -> (Range<usize>, String, usize) {
        let b = &*self.buf;
        let indent = indent_of(b, first);
        let unit = b.indent.unit();
        let body: Vec<String> = (first..=last)
            .map(|r| {
                let line = b.line(r);
                if lines && !line.trim().is_empty() {
                    format!("{unit}{line}")
                } else {
                    line
                }
            })
            .collect();
        let new = format!(
            "{indent}{}\n{}\n{indent}{}",
            before.trim_end(),
            body.join("\n"),
            after.trim_start()
        );
        let caret = indent.chars().count();
        (line_start(b, first)..line_end(b, last), new, caret)
    }

    /// `ys`, `ds`, `cs`, visual `S`; `false` when it could not.
    pub fn surround(&mut self, cmd: Surround, count: Option<usize>) -> bool {
        let heads = self.heads();
        let primary = self.primary();
        let mut edits = Vec::new();
        match cmd {
            Surround::Add {
                target,
                with,
                lines,
            } => {
                let Some((before, after)) = pair(&with, None) else {
                    return false;
                };
                for &h in &heads {
                    let region = if target == Target::Line {
                        // `yss`: the row from its first non-blank.
                        let b = &*self.buf;
                        let row = row_of(b, h);
                        let last = (row + count.unwrap_or(1) - 1).min(last_row(b));
                        Region {
                            range: first_non_blank(b, row)..line_end(b, last),
                            linewise: false,
                        }
                    } else {
                        match self.region(Op::Yank, h, count, &target) {
                            Some((r, _)) => r,
                            None => return false,
                        }
                    };
                    let b = &*self.buf;
                    if region.linewise {
                        let (f, l) = (
                            row_of(b, region.range.start),
                            row_of(b, region.range.end.max(region.range.start)),
                        );
                        edits.push(self.wrap_rows(f, l, &before, &after, lines));
                    } else {
                        // White space ending a motion's text stays outside.
                        let text = b.slice(region.range.clone());
                        let kept = text.trim_end_matches([' ', '\t']).chars().count();
                        let range = region.range.start..region.range.start + kept;
                        edits.push(self.wrap_chars(range, &before, &after, lines));
                    }
                }
            }
            Surround::Delete { ch } | Surround::Change { old: ch, .. } => {
                let (with, lines) = match &cmd {
                    Surround::Change { with, lines, .. } => (Some(with.clone()), *lines),
                    _ => (None, false),
                };
                for &h in &heads {
                    let Some((outer, inner, tag)) = self.surrounding(h, ch, count.unwrap_or(1))
                    else {
                        return false;
                    };
                    let b = &*self.buf;
                    let mut text = b.slice(inner);
                    if "([{<".contains(ch) {
                        text = text.trim_matches([' ', '\t']).to_string();
                    }
                    let new = match &with {
                        None => text,
                        Some(with) => {
                            let attributes = tag.as_deref().and_then(|t| {
                                let t = t.strip_prefix('<')?.strip_suffix('>')?;
                                t.find(char::is_whitespace).map(|i| t[i..].to_string())
                            });
                            let Some((before, after)) = pair(with, attributes.as_deref()) else {
                                return false;
                            };
                            if lines {
                                let indent = indent_of(b, row_of(b, outer.start));
                                on_own_rows(&before, &text, &after, &indent, &b.indent.unit())
                            } else {
                                format!("{before}{text}{after}")
                            }
                        }
                    };
                    edits.push((outer, new, 0));
                }
            }
            Surround::Visual { with } => {
                let Some((before, after)) = pair(&with, None) else {
                    return false;
                };
                let kind = self.visual_kind().unwrap_or(VisualKind::Char);
                let b = &*self.buf;
                match kind {
                    VisualKind::Block => {
                        let (r0, r1, c0, c1) = self.block_rect();
                        for row in r0..=r1 {
                            let start = line_start(b, row);
                            let len = b.line_len(row);
                            if len <= c0 {
                                continue;
                            }
                            let range = start + c0..start + c1.saturating_add(1).min(len);
                            edits.push(self.wrap_chars(range, &before, &after, false));
                        }
                    }
                    VisualKind::Line => {
                        for v in &self.view.visual {
                            let (f, l) = (row_of(b, v.anchor), row_of(b, v.head));
                            edits.push(self.wrap_rows(f.min(l), f.max(l), &before, &after, false));
                        }
                    }
                    VisualKind::Char => {
                        let len = b.len_chars();
                        for v in &self.view.visual {
                            let (s, e) = (v.anchor.min(v.head), v.anchor.max(v.head));
                            edits.push(self.wrap_chars(
                                s..(e + 1).min(len),
                                &before,
                                &after,
                                false,
                            ));
                        }
                    }
                }
                let start = edits.iter().map(|(r, _, _)| r.start).min().unwrap_or(0);
                self.leave_visual(Some(vec![start]));
                if edits.is_empty() {
                    return false;
                }
                let depth = self.buf.undo_depth();
                let caret = edits.iter().find(|(r, _, _)| r.start == start).map(|e| e.2);
                self.edit(edits, 0);
                self.buf.merge_undo_steps(depth);
                let at = clamp_normal(self.buf, start + caret.unwrap_or(0));
                self.set_carets(vec![at], 0);
                return true;
            }
        }
        if edits.is_empty() {
            return false;
        }
        self.edit(edits, primary);
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn with(ch: char, tag: Option<&str>) -> Option<(String, String)> {
        pair(
            &With {
                ch,
                tag: tag.map(str::to_string),
            },
            None,
        )
    }

    #[test]
    fn pairs() {
        let p = |a: &str, b: &str| Some((a.to_string(), b.to_string()));
        assert_eq!(with('b', None), p("(", ")"));
        assert_eq!(with('(', None), p("( ", " )"));
        assert_eq!(with('*', None), p("*", "*"));
        assert_eq!(with('x', None), None);
        assert_eq!(with('t', Some("em")), p("<em>", "</em>"));
        assert_eq!(
            with('t', Some("<a href=\"x\">")),
            p("<a href=\"x\">", "</a>")
        );
        assert_eq!(with('<', Some("br/")), p("<br />", ""));
        assert_eq!(with('t', Some("")), None);
        let kept = pair(
            &With {
                ch: 't',
                tag: Some("p".into()),
            },
            Some(" class=\"x\""),
        );
        assert_eq!(kept, p("<p class=\"x\">", "</p>"));
    }
}
