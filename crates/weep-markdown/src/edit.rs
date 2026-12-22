//! Fleet's `markdown/*` actions as edits on the text: one replacement and
//! the selection after it, in char offsets (as `weep-text` counts them).
//!
//! What each does was read off Fleet 1.48 on Linux (a probe on a scratch
//! file, the text read back from disk; `docs/fleet-probe.md`, "Ported
//! leftovers: markdown-port"):
//!
//! - bold `**`, italic `_` (`*` inside a word), strikethrough `~~`: a
//!   selection is wrapped and
//!   stays selected inside the markers; a selection inside markers, or one
//!   holding them at both ends, loses them (italic takes `*` or `_` off).
//!   With nothing selected the empty pair goes in at the caret, the caret
//!   between, even inside a word or inside markers already there.
//! - code: a selection within a line is wrapped in backticks (or loses
//!   them); one across lines is fenced (` ``` ` on lines of their own, a
//!   line break added where the selection starts or ends inside a line),
//!   the text left selected; nothing selected inserts a backtick pair.
//! - link: a selection becomes `[text]()`, a URL among them, the caret in
//!   the parentheses; nothing selected inserts `[]()` with the caret in the
//!   parentheses, except that a caret inside a link's text takes the link
//!   off and leaves its text.

use std::ops::Range;

/// Char ranges and their new text, made together.
pub type Replacements = Vec<(Range<usize>, String)>;

/// Replace `range` with `text`, then select `selection`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edit {
    pub range: Range<usize>,
    pub text: String,
    pub selection: Range<usize>,
}

/// How many `c` run back from `at` (exclusive) and forward from `at`.
fn run_before(chars: &[char], at: usize, c: char) -> usize {
    chars[..at].iter().rev().take_while(|x| **x == c).count()
}

fn run_after(chars: &[char], at: usize, c: char) -> usize {
    chars[at..].iter().take_while(|x| **x == c).count()
}

/// Whether runs of `left` and `right` marker chars hold a marker `k` long:
/// a single-char marker needs an odd run (`*a*`, `***a***`, but not the
/// bold `**a**`); a double one at least two.
fn holds(left: usize, right: usize, k: usize) -> bool {
    if k == 1 {
        left % 2 == 1 && right % 2 == 1
    } else {
        left >= k && right >= k
    }
}

fn ordered(len: usize, selection: Range<usize>) -> (usize, usize) {
    let (a, b) = (selection.start.min(len), selection.end.min(len));
    (a.min(b), a.max(b))
}

/// The marker off a selection, when the selection is inside it or holds it
/// at both ends; `alternates` are the chars the marker may be written with.
fn unwrap(chars: &[char], start: usize, end: usize, k: usize, alternates: &[char]) -> Option<Edit> {
    for &c in alternates {
        // Around the selection: `**|sel|**`.
        let (l, r) = (run_before(chars, start, c), run_after(chars, end, c));
        if start < end && holds(l, r, k) {
            let inner: String = chars[start..end].iter().collect();
            return Some(Edit {
                range: start - k..end + k,
                text: inner,
                selection: start - k..end - k,
            });
        }
        // Inside the selection: `|**sel**|`.
        if end - start > 2 * k {
            let (l, r) = (
                run_after(&chars[..end], start, c),
                run_before(chars, end, c).min(end - start),
            );
            if l < end - start && holds(l, r, k) {
                let inner: String = chars[start + k..end - k].iter().collect();
                let n = inner.chars().count();
                return Some(Edit {
                    range: start..end,
                    text: inner,
                    selection: start..start + n,
                });
            }
        }
    }
    None
}

/// `markdown/toggle-bold` (`**`), `toggle-italic` (`_`) and
/// `toggle-strikethrough` (`~~`).
pub fn toggle_wrap(text: &str, selection: Range<usize>, marker: &str) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = ordered(chars.len(), selection);
    let mchars: Vec<char> = marker.chars().collect();
    let k = mchars.len();
    // Italic is `*` or `_`, whichever it was written with.
    let alternates: &[char] = if k == 1 && "*_".contains(mchars[0]) {
        &['*', '_']
    } else {
        &mchars[..1]
    };
    if let Some(e) = unwrap(&chars, start, end, k, alternates) {
        return e;
    }
    let inner: String = chars[start..end].iter().collect();
    Edit {
        range: start..end,
        text: format!("{marker}{inner}{marker}"),
        selection: start + k..end + k,
    }
}

/// `markdown/toggle-italic`: `_`, or `*` where a letter or digit touches
/// the selection's ends (an underscore does not emphasise inside a word).
pub fn toggle_italic(text: &str, selection: Range<usize>) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = ordered(chars.len(), selection.clone());
    let word = |c: Option<&char>| c.is_some_and(|c| c.is_alphanumeric());
    let inside = word(start.checked_sub(1).and_then(|i| chars.get(i))) || word(chars.get(end));
    toggle_wrap(text, selection, if inside { "*" } else { "_" })
}

/// `markdown/create-code`.
pub fn create_code(text: &str, selection: Range<usize>) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let len = chars.len();
    let (start, end) = ordered(len, selection);
    if !chars[start..end].contains(&'\n') {
        return toggle_wrap(text, start..end, "`");
    }
    let inner: String = chars[start..end].iter().collect();
    let before = if start > 0 && chars[start - 1] != '\n' {
        "\n"
    } else {
        ""
    };
    let after = if end < len && chars[end] != '\n' {
        "\n"
    } else {
        ""
    };
    let open = start + before.len() + 4;
    let n = inner.chars().count();
    Edit {
        range: start..end,
        text: format!("{before}```\n{inner}\n```{after}"),
        selection: open..open + n,
    }
}

/// The link `[text](dest)` whose text holds `at`, on `at`'s line: its whole
/// range and its text's.
fn link_at(chars: &[char], at: usize) -> Option<(Range<usize>, Range<usize>)> {
    let line_start = chars[..at]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let line_end = chars[at..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |i| at + i);
    let open = (line_start..at).rev().find(|&i| chars[i] == '[')?;
    if chars[open..at].contains(&']') {
        return None;
    }
    let close = (at..line_end).find(|&i| chars[i] == ']')?;
    if chars[at..close].contains(&'[') || chars.get(close + 1) != Some(&'(') {
        return None;
    }
    let paren = (close + 2..line_end).find(|&i| chars[i] == ')')?;
    Some((open..paren + 1, open + 1..close))
}

/// `markdown/create-link`.
pub fn create_link(text: &str, selection: Range<usize>) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = ordered(chars.len(), selection);
    if start == end {
        if let Some((whole, inner)) = link_at(&chars, start) {
            let text: String = chars[inner.clone()].iter().collect();
            let caret = start - 1;
            return Edit {
                range: whole,
                text,
                selection: caret..caret,
            };
        }
        return Edit {
            range: start..end,
            text: "[]()".into(),
            selection: start + 3..start + 3,
        };
    }
    let inner: String = chars[start..end].iter().collect();
    let caret = start + 1 + (end - start) + 2;
    Edit {
        range: start..end,
        text: format!("[{inner}]()"),
        selection: caret..caret,
    }
}

// ---- lines: headings and lists ----------------------------------------------
//
// WEEP's own (`weep/markdown/set-heading-*`, `toggle-*-list`), for the
// selection toolbar (`crates/weep/src/editor/md_select.rs`), after the
// JetBrains IDEs' floating toolbar; Fleet 1.48 has no such actions.

/// The chars of the line holding `at`: its start and its end before the
/// line break.
fn line_of(chars: &[char], at: usize) -> Range<usize> {
    let at = at.min(chars.len());
    let start = chars[..at]
        .iter()
        .rposition(|c| *c == '\n')
        .map_or(0, |i| i + 1);
    let end = chars[at..]
        .iter()
        .position(|c| *c == '\n')
        .map_or(chars.len(), |i| at + i);
    start..end
}

/// An ATX heading's marker on a line: where it starts (after up to three
/// spaces), its level, and where the heading's text starts.
fn heading_marker(line: &[char]) -> Option<(usize, usize, usize)> {
    let indent = line.iter().take_while(|c| **c == ' ').count();
    if indent > 3 {
        return None;
    }
    let level = run_after(line, indent, '#');
    let after = indent + level;
    if !(1..=6).contains(&level) || line.get(after).is_some_and(|c| *c != ' ' && *c != '\t') {
        return None;
    }
    let text = after
        + line[after..]
            .iter()
            .take_while(|c| **c == ' ' || **c == '\t')
            .count();
    Some((indent, level, text))
}

/// The level of the ATX heading on the line holding `at`: 1 to 6, 0 for a
/// line that is none.
pub fn heading_level(text: &str, at: usize) -> usize {
    let chars: Vec<char> = text.chars().collect();
    let line = line_of(&chars, at);
    heading_marker(&chars[line]).map_or(0, |(_, level, _)| level)
}

/// The line the selection starts on made a heading of `level` (1 to 6),
/// or with 0 a plain line: its `#` marker put, changed or taken off. The
/// selection stays on its text.
pub fn set_heading(text: &str, selection: Range<usize>, level: usize) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = ordered(chars.len(), selection);
    let line = line_of(&chars, start);
    let level = level.min(6);
    let (from, old_text) = match heading_marker(&chars[line.clone()]) {
        Some((indent, _, text)) => (line.start + indent, line.start + text),
        None => {
            let indent = chars[line.clone()]
                .iter()
                .take_while(|c| **c == ' ')
                .count()
                .min(3);
            (line.start + indent, line.start + indent)
        }
    };
    let marker = if level == 0 {
        String::new()
    } else {
        format!("{} ", "#".repeat(level))
    };
    let new_text = from + marker.chars().count();
    // A place in the old marker goes to the text's start; one after it moves
    // with the text.
    let moved = |x: usize| {
        if x >= old_text {
            x - old_text + new_text
        } else if x > from {
            new_text
        } else {
            x
        }
    };
    Edit {
        range: from..old_text,
        text: marker,
        selection: moved(start)..moved(end),
    }
}

/// A list a line can be made an item of.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum ListKind {
    /// `- item`.
    Bullet,
    /// `1. item`.
    Numbered,
    /// `- [ ] item`.
    Task,
}

/// A list item's marker on a line: where it starts (after the indent),
/// where the item's text starts, and its kind.
fn list_marker(line: &[char]) -> Option<(usize, usize, ListKind)> {
    let indent = line
        .iter()
        .take_while(|c| **c == ' ' || **c == '\t')
        .count();
    let rest = &line[indent..];
    let spaces = |from: usize| rest[from..].iter().take_while(|c| **c == ' ').count();
    if matches!(rest.first(), Some('-' | '*' | '+')) && rest.get(1) == Some(&' ') {
        let text = 1 + spaces(1);
        let boxed = rest.get(text) == Some(&'[')
            && matches!(rest.get(text + 1), Some(' ' | 'x' | 'X'))
            && rest.get(text + 2) == Some(&']')
            && rest.get(text + 3).is_none_or(|c| *c == ' ');
        return Some(if boxed {
            let after = text + 3;
            (indent, indent + after + spaces(after), ListKind::Task)
        } else {
            (indent, indent + text, ListKind::Bullet)
        });
    }
    let digits = rest.iter().take_while(|c| c.is_ascii_digit()).count();
    if (1..=9).contains(&digits)
        && matches!(rest.get(digits), Some('.' | ')'))
        && rest.get(digits + 1) == Some(&' ')
    {
        let text = digits + 1;
        return Some((indent, indent + text + spaces(text), ListKind::Numbered));
    }
    None
}

/// The lines the selection touches made items of a `kind` list, or, when
/// every one of them is one already, plain lines again. A line that is an
/// item of another kind changes its marker (a task keeps its box's mark);
/// empty lines among them are left; a numbered list counts from 1. The
/// lines stay selected, whole.
pub fn toggle_list(text: &str, selection: Range<usize>, kind: ListKind) -> Edit {
    let chars: Vec<char> = text.chars().collect();
    let (start, end) = ordered(chars.len(), selection);
    let first = line_of(&chars, start);
    // A selection that ends at a line's start does not take that line.
    let last_at = if end > start && end > first.end && chars[end - 1] == '\n' {
        end - 1
    } else {
        end
    };
    let last = line_of(&chars, last_at.max(first.start));
    let range = first.start..last.end.max(first.end);
    let lines: Vec<&[char]> = chars[range.clone()].split(|c| *c == '\n').collect();
    let blank = |l: &[char]| l.iter().all(|c| c.is_whitespace());
    let one = lines.len() == 1;
    let all = lines
        .iter()
        .filter(|l| one || !blank(l))
        .all(|l| list_marker(l).is_some_and(|(_, _, k)| k == kind));
    let mut number = 0;
    let made: Vec<String> = lines
        .iter()
        .map(|line| {
            if !one && blank(line) {
                return line.iter().collect();
            }
            let indent = line
                .iter()
                .take_while(|c| **c == ' ' || **c == '\t')
                .count();
            let found = list_marker(line);
            let body = found.map_or(indent, |(_, text, _)| text);
            let marker = if all {
                String::new()
            } else {
                match kind {
                    ListKind::Bullet => "- ".to_string(),
                    ListKind::Numbered => {
                        number += 1;
                        format!("{number}. ")
                    }
                    // A task that is one keeps its box as it is.
                    ListKind::Task => match found {
                        Some((at, text, ListKind::Task)) => {
                            let kept: String = line[at..text].iter().collect();
                            format!("- {}", kept[2..].trim_start())
                        }
                        _ => "- [ ] ".to_string(),
                    },
                }
            };
            let head: String = line[..indent].iter().collect();
            let tail: String = line[body..].iter().collect();
            format!("{head}{marker}{tail}")
        })
        .collect();
    let text = made.join("\n");
    let len = text.chars().count();
    Edit {
        selection: range.start..range.start + len,
        range,
        text,
    }
}

/// One edit per selection (several carets), as replacements to make
/// together and the selections after them, each moved past the edits
/// before it. `None` when two edits would overlap.
pub fn for_each(
    text: &str,
    selections: &[Range<usize>],
    edit: impl Fn(&str, Range<usize>) -> Edit,
) -> Option<(Replacements, Vec<Range<usize>>)> {
    let mut edits: Vec<Edit> = selections.iter().map(|s| edit(text, s.clone())).collect();
    edits.sort_by_key(|e| (e.range.start, e.range.end));
    if edits.windows(2).any(|w| w[0].range.end > w[1].range.start) {
        return None;
    }
    let mut shift: isize = 0;
    let mut after = Vec::with_capacity(edits.len());
    for e in &edits {
        let moved = |x: usize| (x as isize + shift).max(0) as usize;
        after.push(moved(e.selection.start)..moved(e.selection.end));
        shift += e.text.chars().count() as isize - e.range.len() as isize;
    }
    let replacements = edits.into_iter().map(|e| (e.range, e.text)).collect();
    Some((replacements, after))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Applies an edit and marks the selection after it with `[` `]`
    /// (one `|` when empty).
    fn apply(text: &str, e: &Edit) -> String {
        let chars: Vec<char> = text.chars().collect();
        let mut out: String = chars[..e.range.start].iter().collect();
        out.push_str(&e.text);
        out.extend(&chars[e.range.end..]);
        let mut chars: Vec<char> = out.chars().collect();
        if e.selection.is_empty() {
            chars.insert(e.selection.start, '|');
        } else {
            chars.insert(e.selection.end, '}');
            chars.insert(e.selection.start, '{');
        }
        chars.into_iter().collect()
    }

    /// `text` with the selection marked as [`apply`] marks it, run through `f`.
    fn run(marked: &str, f: impl Fn(&str, Range<usize>) -> Edit) -> String {
        let (text, sel) = if let Some(at) = marked.find('|') {
            let at_c = marked[..at].chars().count();
            (marked.replacen('|', "", 1), at_c..at_c)
        } else {
            let s = marked[..marked.find('{').unwrap()].chars().count();
            let e = marked[..marked.find('}').unwrap()].chars().count() - 1;
            (marked.replacen('{', "", 1).replacen('}', "", 1), s..e)
        };
        apply(&text, &f(&text, sel))
    }

    fn bold(m: &str) -> String {
        run(m, |t, s| toggle_wrap(t, s, "**"))
    }
    fn italic(m: &str) -> String {
        run(m, toggle_italic)
    }

    /// The cases read off Fleet (`docs/fleet-probe.md`).
    #[test]
    fn bold_as_fleet_does_it() {
        assert_eq!(bold("alpha {beta} gamma"), "alpha **{beta}** gamma");
        assert_eq!(bold("alpha **{beta}** gamma"), "alpha {beta} gamma");
        assert_eq!(bold("{alpha beta gamma}"), "**{alpha beta gamma}**");
        // No selection: the pair at the caret, inside a word or markers too.
        assert_eq!(bold("alpha be|ta gamma"), "alpha be**|**ta gamma");
        assert_eq!(bold("alpha | gamma"), "alpha **|** gamma");
        assert_eq!(bold("alpha **be|ta** gamma"), "alpha **be**|**ta** gamma");
        // Kept from the old estimates: markers selected with the text.
        assert_eq!(bold("a {**bc**} d"), "a {bc} d");
        assert_eq!(bold("{***x***}"), "{*x*}");
    }

    #[test]
    fn italic_is_an_underscore_and_takes_either_off() {
        assert_eq!(italic("alpha {beta} gamma"), "alpha _{beta}_ gamma");
        assert_eq!(italic("alpha *{beta}* gamma"), "alpha {beta} gamma");
        assert_eq!(italic("alpha _{beta}_ gamma"), "alpha {beta} gamma");
        assert_eq!(italic("alpha {beta gamma}"), "alpha _{beta gamma}_");
        // No selection: `_` between spaces, `*` inside a word (Fleet's).
        assert_eq!(italic("alpha | gamma"), "alpha _|_ gamma");
        assert_eq!(italic("alpha be|ta gamma"), "alpha be*|*ta gamma");
        assert_eq!(italic("_b|eta_"), "_b*|*eta_");
        assert_eq!(italic("*b|eta*"), "*b*|*eta*");
        assert_eq!(italic("**|beta**"), "***|*beta**");
        // `**x**` is bold: italic goes around it.
        assert_eq!(italic("**{x}**"), "**_{x}_**");
    }

    #[test]
    fn strikethrough_and_multibyte() {
        assert_eq!(
            run("é {ü} ö", |t, s| toggle_wrap(t, s, "~~")),
            "é ~~{ü}~~ ö"
        );
        assert_eq!(run("~~{ü}~~", |t, s| toggle_wrap(t, s, "~~")), "{ü}");
        assert_eq!(
            run("~~b|eta~~", |t, s| toggle_wrap(t, s, "~~")),
            "~~b~~|~~eta~~"
        );
    }

    #[test]
    fn code_inline_or_fenced() {
        assert_eq!(
            run("alpha {beta} gamma", create_code),
            "alpha `{beta}` gamma"
        );
        assert_eq!(
            run("alpha `{beta}` gamma", create_code),
            "alpha {beta} gamma"
        );
        assert_eq!(run("{one two}", create_code), "`{one two}`");
        assert_eq!(run("alpha be|ta", create_code), "alpha be`|`ta");
        assert_eq!(run("`b|eta`", create_code), "`b`|`eta`");
        // Whole lines are fenced; a selection inside lines gets its own.
        assert_eq!(
            run("x\n{one two\nthree four}\ny", create_code),
            "x\n```\n{one two\nthree four}\n```\ny"
        );
        assert_eq!(
            run("two {three\nfour f}ive", create_code),
            "two \n```\n{three\nfour f}\n```\nive"
        );
    }

    #[test]
    fn links() {
        assert_eq!(
            run("alpha {beta} gamma", create_link),
            "alpha [beta](|) gamma"
        );
        // A URL is text like any other.
        assert_eq!(
            run("see {https://x.org} now", create_link),
            "see [https://x.org](|) now"
        );
        assert_eq!(run("alpha be|ta", create_link), "alpha be[](|)ta");
        // A caret in a link's text takes the link off.
        assert_eq!(
            run("alpha [be|ta]() gamma", create_link),
            "alpha be|ta gamma"
        );
        assert_eq!(run("a [x|](u) b", create_link), "a x| b");
        assert_eq!(run("a [x] |b", create_link), "a [x] [](|)b");
    }

    #[test]
    fn every_caret_gets_its_edit() {
        let text = "alpha beta gamma\nalpha beta gamma\n";
        let (edits, after) =
            for_each(text, &[8..8, 25..25], |t, s| toggle_wrap(t, s, "**")).unwrap();
        assert_eq!(edits, vec![(8..8, "****".into()), (25..25, "****".into())]);
        assert_eq!(after, vec![10..10, 31..31]);
        // Overlapping edits are refused.
        assert!(for_each("a b", &[0..1, 0..1], |t, s| toggle_wrap(t, s, "**")).is_none());
    }

    fn applied(text: &str, e: &Edit) -> (String, String) {
        let chars: Vec<char> = text.chars().collect();
        let mut out: String = chars[..e.range.start].iter().collect();
        out.push_str(&e.text);
        out.extend(chars[e.range.end..].iter());
        let selected: String = out
            .chars()
            .skip(e.selection.start)
            .take(e.selection.len())
            .collect();
        (out, selected)
    }

    #[test]
    fn a_line_is_made_a_heading_or_a_plain_line() {
        let text = "one\ntwo words\nthree";
        // "words" selected on the second line.
        let (out, selected) = applied(text, &set_heading(text, 8..13, 2));
        assert_eq!(out, "one\n## two words\nthree");
        assert_eq!(selected, "words");
        assert_eq!(heading_level(&out, 6), 2);
        assert_eq!(heading_level(&out, 0), 0);
        // Another level, then none.
        let (h4, selected) = applied(&out, &set_heading(&out, 11..16, 4));
        assert_eq!(h4, "one\n#### two words\nthree");
        assert_eq!(selected, "words");
        let (plain, selected) = applied(&h4, &set_heading(&h4, 13..18, 0));
        assert_eq!(plain, text);
        assert_eq!(selected, "words");
        // A caret in the marker lands on the text; `#tag` is no heading.
        let e = set_heading("### a", 1..1, 1);
        assert_eq!(applied("### a", &e).0, "# a");
        assert_eq!(e.selection, 2..2);
        assert_eq!(heading_level("#tag", 0), 0);
        assert_eq!(heading_level("#", 0), 1);
        assert_eq!(applied("#tag", &set_heading("#tag", 0..0, 1)).0, "# #tag");
    }

    #[test]
    fn lines_are_made_a_list_and_plain_again() {
        let text = "a\nb\n\nc\nd";
        // From inside "a" to inside "c".
        let e = toggle_list(text, 0..6, ListKind::Bullet);
        let (out, selected) = applied(text, &e);
        assert_eq!(out, "- a\n- b\n\n- c\nd");
        assert_eq!(selected, "- a\n- b\n\n- c");
        // Numbered over them, counting past the empty line.
        let (numbered, _) = applied(&out, &toggle_list(&out, 0..12, ListKind::Numbered));
        assert_eq!(numbered, "1. a\n2. b\n\n3. c\nd");
        // Tasks, then off again.
        let (tasks, _) = applied(&numbered, &toggle_list(&numbered, 0..14, ListKind::Task));
        assert_eq!(tasks, "- [ ] a\n- [ ] b\n\n- [ ] c\nd");
        let (plain, selected) = applied(&tasks, &toggle_list(&tasks, 0..24, ListKind::Task));
        assert_eq!(plain, text);
        assert_eq!(selected, "a\nb\n\nc");
    }

    #[test]
    fn a_list_keeps_its_indent_and_a_tasks_mark() {
        let text = "  * a\n  - [x] b";
        let (out, _) = applied(text, &toggle_list(text, 0..16, ListKind::Task));
        assert_eq!(out, "  - [ ] a\n  - [x] b");
        let (bullets, _) = applied(&out, &toggle_list(&out, 0..19, ListKind::Bullet));
        assert_eq!(bullets, "  - a\n  - b");
        // A selection ending at a line's start leaves that line.
        let text = "a\nb\n";
        assert_eq!(
            applied(text, &toggle_list(text, 0..2, ListKind::Bullet)).0,
            "- a\nb\n"
        );
        // A caret on an empty line starts an item.
        assert_eq!(
            applied("", &toggle_list("", 0..0, ListKind::Numbered)).0,
            "1. "
        );
    }
}
