//! tpope's commentary, as IdeaVim emulates it (`commentary`, on by
//! default): `gc{motion}`, `gcc` and visual `gc` comment whole rows with
//! the language's marks, or take them away when every row that is not
//! blank has them; `gc` after an operator is the block of commented rows
//! around the caret (`dgc`, `cgc`).

use crate::engine::*;
use crate::motion::*;

/// Whether `line` holds a comment between `open` and `close` (`close`
/// empty for a line comment), white space around it aside.
pub(crate) fn is_commented(line: &str, open: &str, close: &str) -> bool {
    let t = line.trim();
    !t.is_empty()
        && t.starts_with(open)
        && t.ends_with(close)
        && t.len() >= open.len() + close.len()
}

/// `line` commented at char column `indent` (every row of the range is
/// indented at least that far), one space inside each mark.
pub(crate) fn comment_line(line: &str, indent: usize, open: &str, close: &str) -> String {
    let head: String = line.chars().take(indent).collect();
    let rest: String = line.chars().skip(indent).collect();
    if close.is_empty() {
        return format!("{head}{open} {rest}");
    }
    let body = rest.trim_end();
    let tail = &rest[body.len()..];
    format!("{head}{open} {body} {close}{tail}")
}

/// `line` without its comment marks, and one space inside each when it has
/// one.
pub(crate) fn uncomment_line(line: &str, open: &str, close: &str) -> String {
    let lead = line.len() - line.trim_start().len();
    let (head, rest) = line.split_at(lead);
    let Some(rest) = rest.strip_prefix(open) else {
        return line.to_string();
    };
    let rest = rest.strip_prefix(' ').unwrap_or(rest);
    if close.is_empty() {
        return format!("{head}{rest}");
    }
    let body = rest.trim_end();
    let tail = &rest[body.len()..];
    let body = body.strip_suffix(close).unwrap_or(body);
    let body = body.strip_suffix(' ').unwrap_or(body);
    format!("{head}{body}{tail}")
}

impl Exec<'_> {
    /// The marks `gc` comments with: the line comment's, else the block
    /// comment's (each row wrapped), trimmed.
    fn comment_marks(&self) -> Option<(String, String)> {
        if let Some(l) = self
            .ctx
            .line_comment
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            return Some((l.to_string(), String::new()));
        }
        let (open, close) = self.ctx.block_comment?;
        let (open, close) = (open.trim(), close.trim());
        (!open.is_empty() && !close.is_empty()).then(|| (open.to_string(), close.to_string()))
    }

    /// Comments or uncomments the rows of each range (first and last row);
    /// `false` when the language has no comment marks.
    pub fn toggle_comments(&mut self, ranges: &[(usize, usize)]) -> bool {
        let Some((open, close)) = self.comment_marks() else {
            return false;
        };
        let b = &*self.buf;
        let mut edits = Vec::new();
        let mut done = std::collections::HashSet::new();
        for &(first, last) in ranges {
            let lines: Vec<String> = (first..=last).map(|r| b.line(r)).collect();
            let blank = |t: &String| t.trim().is_empty();
            let uncomment = lines
                .iter()
                .all(|t| blank(t) || is_commented(t, &open, &close));
            let indent = lines
                .iter()
                .filter(|t| !blank(t))
                .map(|t| t.chars().take_while(|c| is_blank_char(*c)).count())
                .min()
                .unwrap_or(0);
            for (k, t) in lines.iter().enumerate() {
                if blank(t) || !done.insert(first + k) {
                    continue;
                }
                let new = if uncomment {
                    uncomment_line(t, &open, &close)
                } else {
                    comment_line(t, indent, &open, &close)
                };
                if new != *t {
                    let start = line_start(b, first + k);
                    edits.push((start..start + t.chars().count(), new));
                }
            }
        }
        if !edits.is_empty() {
            edits.sort_by_key(|(r, _)| r.start);
            self.note_line_undo();
            self.cur.replace_ranges_in_place(self.buf, edits);
        }
        true
    }

    /// The rows of the comment block around `at` for `gc` after an
    /// operator: the commented rows next to its own, blank rows between
    /// them included, but not those leading it (nor, for `cgc`, those
    /// trailing it). `None` when its row is no comment.
    pub fn comment_block(&self, at: usize, inner: bool) -> Option<(usize, usize)> {
        let (open, close) = self.comment_marks()?;
        let b = &*self.buf;
        let last = last_row(b);
        let row = row_of(b, at).min(last);
        let is = |r: usize| is_commented(&b.line(r), &open, &close);
        if !is(row) {
            return None;
        }
        let part = |r: usize| row_is_blank(b, r) || is(r);
        let (mut first, mut end) = (row, row);
        while first > 0 && part(first - 1) {
            first -= 1;
        }
        while end < last && part(end + 1) {
            end += 1;
        }
        while row_is_blank(b, first) {
            first += 1;
        }
        while inner && row_is_blank(b, end) {
            end -= 1;
        }
        Some((first, end))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn marks_on_and_off() {
        assert_eq!(comment_line("    a b", 2, "//", ""), "  //   a b");
        assert_eq!(comment_line("  a ", 2, "/*", "*/"), "  /* a */ ");
        assert_eq!(uncomment_line("  // a", "//", ""), "  a");
        assert_eq!(uncomment_line("  //a", "//", ""), "  a");
        assert_eq!(uncomment_line("  /* a */ ", "/*", "*/"), "  a ");
        assert!(is_commented("  //x", "//", ""));
        assert!(!is_commented("  x // y", "//", ""));
        assert!(!is_commented("/*/", "/*", "*/"));
    }
}
