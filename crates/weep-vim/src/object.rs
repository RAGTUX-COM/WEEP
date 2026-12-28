//! Vim's text objects (`iw`, `a(`, `it`, `ip`...) as the char range they
//! take around a caret, and whether they go by whole rows.

use crate::motion::*;
use std::ops::Range;
use weep_text::Buffer;

/// A text object's range; `linewise` for whole rows (`ip`, and `i{` whose
/// braces stand on rows of their own).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Span {
    pub range: Range<usize>,
    pub linewise: bool,
}

fn chars(range: Range<usize>) -> Option<Span> {
    Some(Span {
        range,
        linewise: false,
    })
}

/// The object `name` (`w`, `W`, `s`, `p`, a bracket, a quote, `t`; the
/// plugins' `a` argument, `i` and `I` indent, `e` entire) around `at`,
/// `inner` for `i`, the `count`th enclosing for brackets, tags and
/// arguments.
pub fn object(b: &Buffer, at: usize, name: char, inner: bool, count: usize) -> Option<Span> {
    let count = count.max(1);
    match name {
        'w' | 'W' => word(b, at, name == 'W', inner, count),
        's' => sentence(b, at, inner),
        'p' => paragraph(b, at, inner, count),
        '(' | ')' | 'b' => bracket(b, at, '(', ')', inner, count),
        '[' | ']' => bracket(b, at, '[', ']', inner, count),
        '{' | '}' | 'B' => bracket(b, at, '{', '}', inner, count),
        '<' | '>' => bracket(b, at, '<', '>', inner, count),
        '"' | '\'' | '`' => quote(b, at, name, inner),
        't' => tag(b, at, inner, count),
        'a' => argument(b, at, inner, count),
        'i' => indent(b, at, !inner, false),
        'I' => indent(b, at, !inner, !inner),
        'e' => entire(b, inner),
        _ => None,
    }
}

/// `iw`, `aw`: runs of one class on the caret's row.
fn word(b: &Buffer, at: usize, big: bool, inner: bool, count: usize) -> Option<Span> {
    let row = row_of(b, at);
    let start = line_start(b, row);
    let end = line_end(b, row);
    if start == end {
        return chars(start..start);
    }
    let class_at = |p: usize| class(ch(b, p), big);
    let run_end = |p: usize| {
        let c = class_at(p);
        let mut q = p;
        while q < end && class_at(q) == c {
            q += 1;
        }
        q
    };
    let mut from = at.min(end - 1);
    while from > start && class_at(from - 1) == class_at(at.min(end - 1)) {
        from -= 1;
    }
    let mut to = from;
    let mut leading_white = false;
    for i in 0..count {
        if to >= end {
            break;
        }
        let on_white = class_at(to) == 0;
        to = run_end(to);
        if !inner {
            if on_white {
                // White first: it and the word after it.
                if to < end {
                    to = run_end(to);
                }
            } else if to < end && class_at(to) == 0 {
                to = run_end(to);
            } else if i == 0 {
                leading_white = true;
            }
        }
    }
    if leading_white {
        // No white after the word: take the white before it instead.
        while from > start && class_at(from - 1) == 0 {
            from -= 1;
        }
    }
    chars(from..to)
}

/// `is`, `as`.
fn sentence(b: &Buffer, at: usize, inner: bool) -> Option<Span> {
    let len = b.len_chars();
    let start = if sentence_starts_at(b, at) {
        at
    } else {
        sentence_backward(b, at)
    };
    let mut next = start + 1;
    while next < len && !sentence_starts_at(b, next) {
        next += 1;
    }
    let mut end = next;
    if inner {
        while end > start && ch(b, end - 1).is_whitespace() {
            end -= 1;
        }
    }
    chars(start..end)
}

/// `ip`, `ap`: rows alike in being blank or not, with the blank rows after
/// them for `ap` (before, when none follow).
fn paragraph(b: &Buffer, at: usize, inner: bool, count: usize) -> Option<Span> {
    let last = last_row(b);
    let row = row_of(b, at).min(last);
    let blank = row_is_blank(b, row);
    let mut first = row;
    while first > 0 && row_is_blank(b, first - 1) == blank {
        first -= 1;
    }
    let extend = |end: &mut usize, kind: bool| {
        while *end < last && row_is_blank(b, *end + 1) == kind {
            *end += 1;
        }
    };
    let mut end = row;
    extend(&mut end, blank);
    let wanted = if inner { count } else { 2 * count };
    let mut runs = 1;
    let mut blank_after = false;
    while runs < wanted && end < last {
        end += 1;
        let kind = row_is_blank(b, end);
        blank_after |= kind;
        extend(&mut end, kind);
        runs += 1;
    }
    if !inner && !blank && !blank_after {
        while first > 0 && row_is_blank(b, first - 1) {
            first -= 1;
        }
    }
    Some(Span {
        range: line_start(b, first)..line_with_break(b, end).end,
        linewise: true,
    })
}

/// `i(`, `a(` and their kin: the `count`th pair enclosing `at` (a bracket
/// under the caret is its own pair).
fn bracket(
    b: &Buffer,
    at: usize,
    open: char,
    close: char,
    inner: bool,
    count: usize,
) -> Option<Span> {
    let c = ch(b, at);
    let mut from = if c == open {
        Some(at)
    } else {
        scan_unmatched(b, at, open, close, false)
    };
    for _ in 1..count {
        from = scan_unmatched(b, from?, open, close, false);
    }
    let from = from?;
    let to = scan_unmatched(b, from + 1, open, close, true)?;
    if !inner {
        return chars(from..to + 1);
    }
    let mut start = from + 1;
    let mut end = to;
    // A block whose braces close their rows: its inner rows, whole.
    if ch(b, start) == '\n' {
        let close_row = row_of(b, to);
        let close_start = line_start(b, close_row);
        if (close_start..to).all(|p| is_blank_char(ch(b, p))) && close_row > row_of(b, from) + 1 {
            start += 1;
            end = close_start;
            return Some(Span {
                range: start..end,
                linewise: true,
            });
        }
        start += 1;
    }
    if start > end {
        start = end;
    }
    chars(start..end)
}

/// `i"`, `a"`: the quoted text on the caret's row.
fn quote(b: &Buffer, at: usize, q: char, inner: bool) -> Option<Span> {
    let row = row_of(b, at);
    let start = line_start(b, row);
    let line: Vec<char> = b.line(row).chars().collect();
    let col = at - start;
    let quotes: Vec<usize> = (0..line.len())
        .filter(|&i| line[i] == q && (i == 0 || line[i - 1] != '\\'))
        .collect();
    // The pair holding the caret, a quote under it counted by its place.
    let mut pair = None;
    for p in quotes.chunks(2) {
        if p.len() == 2 && p[0] <= col && col <= p[1] {
            pair = Some((p[0], p[1]));
            break;
        }
    }
    if pair.is_none() {
        // Between two pairs, or before the first: the next pair on the row.
        let i = quotes.iter().position(|&p| p > col)?;
        let rest = &quotes[i..];
        if rest.len() >= 2 {
            pair = Some((rest[0], rest[1]));
        }
    }
    let (open, close) = pair?;
    if inner {
        return chars(start + open + 1..start + close);
    }
    let mut from = open;
    let mut to = close + 1;
    if to < line.len() && is_blank_char(line[to]) {
        while to < line.len() && is_blank_char(line[to]) {
            to += 1;
        }
    } else {
        while from > 0 && is_blank_char(line[from - 1]) {
            from -= 1;
        }
    }
    chars(start + from..start + to)
}

/// `it`, `at`: the `count`th element enclosing `at`, from its tags.
fn tag(b: &Buffer, at: usize, inner: bool, count: usize) -> Option<Span> {
    let text: Vec<char> = b.slice(0..b.len_chars()).chars().collect();
    // Every element as (open tag's range, close tag's range).
    let mut stack: Vec<(String, Range<usize>)> = Vec::new();
    let mut pairs: Vec<(Range<usize>, Range<usize>)> = Vec::new();
    let mut i = 0;
    while i < text.len() {
        if text[i] != '<' {
            i += 1;
            continue;
        }
        let Some(len) = text[i..].iter().position(|&c| c == '>') else {
            break;
        };
        let inside: String = text[i + 1..i + len].iter().collect();
        let range = i..i + len + 1;
        i += len + 1;
        if inside.starts_with('!') || inside.starts_with('?') || inside.ends_with('/') {
            continue;
        }
        if let Some(name) = inside.strip_prefix('/') {
            let name = name.trim().to_string();
            if let Some(k) = stack.iter().rposition(|(n, _)| *n == name) {
                let (_, open) = stack[k].clone();
                stack.truncate(k);
                pairs.push((open, range));
            }
        } else {
            let name: String = inside.chars().take_while(|c| !c.is_whitespace()).collect();
            if !name.is_empty() {
                stack.push((name, range));
            }
        }
    }
    let mut around: Vec<&(Range<usize>, Range<usize>)> = pairs
        .iter()
        .filter(|(open, close)| open.start <= at && at < close.end)
        .collect();
    around.sort_by_key(|(open, close)| close.end - open.start);
    let (open, close) = around.get(count - 1)?;
    if inner {
        chars(open.end..close.start)
    } else {
        chars(open.start..close.end)
    }
}

/// `ia`, `aa` (argtextobj, targets.vim): an item between the commas of the
/// nearest `()`, `[]`, `{}` or `<>` around `at`, the brackets and quotes
/// inside it skipped. `aa` takes one comma with it and the white space
/// after it, or for the last item the comma and white space before it.
fn argument(b: &Buffer, at: usize, inner: bool, count: usize) -> Option<Span> {
    let text: Vec<char> = b.text().chars().collect();
    let (pairs, commas) = brackets(&text);
    let mut around: Vec<(usize, usize)> = pairs
        .into_iter()
        .filter(|&(open, close)| open < at && at <= close)
        .collect();
    around.sort_by_key(|&(open, close)| close - open);
    let (open, close) = *around.get(count - 1)?;
    let mut bounds = vec![open];
    bounds.extend(
        commas
            .iter()
            .filter(|&&(_, owner)| owner == open)
            .map(|&(p, _)| p),
    );
    bounds.push(close);
    // The comma under the caret ends the argument before it.
    let i = (0..bounds.len() - 1).find(|&i| bounds[i] < at && at <= bounds[i + 1])?;
    let trim = |mut s: usize, mut e: usize| {
        while s < e && text[s].is_whitespace() {
            s += 1;
        }
        while e > s && text[e - 1].is_whitespace() {
            e -= 1;
        }
        (s, e)
    };
    let (s, e) = trim(bounds[i] + 1, bounds[i + 1]);
    if inner {
        return chars(s..e);
    }
    let last = bounds.len() - 2;
    if i < last {
        let (next, _) = trim(bounds[i + 1] + 1, bounds[i + 2]);
        chars(s..next)
    } else if i > 0 {
        let (_, prev) = trim(bounds[i - 1] + 1, bounds[i]);
        chars(prev..e)
    } else {
        chars(s..e)
    }
}

/// Every argument and parameter of the text, each with the comma after it
/// and no blanks, in text order (Helix mode's `]a`): what lies between the
/// commas of a call's or a definition's list, `(` or `<` right after a name
/// or a bracket, or a parameter list with a blank before it (an anonymous
/// function's, one an arrow follows). A `{}` body, an array, a tuple and a
/// condition's parentheses are none, what lies inside them is looked at.
/// One pass over the text and one over its brackets.
pub fn all_arguments(text: &[char]) -> Vec<Range<usize>> {
    let (pairs, commas) = brackets(text);
    let mut lists: std::collections::HashMap<usize, Vec<usize>> = Default::default();
    for (at, owner) in commas {
        lists.entry(owner).or_default().push(at);
    }
    let named = |open: usize| {
        let Some(before) = open.checked_sub(1).map(|i| text[i]) else {
            return false;
        };
        is_keyword(before) || matches!(before, ')' | ']' | '>' | ':')
    };
    let anonymous = |open: usize, close: usize| {
        let mut end = open;
        while end > 0 && text[end - 1].is_whitespace() {
            end -= 1;
        }
        let mut start = end;
        while start > 0 && end - start < 9 && is_keyword(text[start - 1]) {
            start -= 1;
        }
        let word: String = text[start..end].iter().collect();
        let mut after = text[close + 1..]
            .iter()
            .skip_while(|c| c.is_whitespace())
            .take(2);
        matches!(word.as_str(), "function" | "func" | "fun" | "fn")
            || (after.next(), after.next()) == (Some(&'='), Some(&'>'))
    };
    let mut out = Vec::new();
    for (open, close) in pairs {
        let list = match text[open] {
            '(' => named(open) || anonymous(open, close),
            '<' => named(open),
            _ => false,
        };
        if !list {
            continue;
        }
        let mut from = open + 1;
        let mut ends = lists.remove(&open).unwrap_or_default();
        ends.push(close);
        for end in ends {
            let start = (from..end).find(|&i| !text[i].is_whitespace());
            if let Some(start) = start {
                let last = (start..end).rev().find(|&i| !text[i].is_whitespace());
                let stop = if end < close {
                    end + 1
                } else {
                    last.unwrap_or(start) + 1
                };
                out.push(start..stop);
            }
            from = end + 1;
        }
    }
    out.sort_by_key(|r| (r.start, r.end));
    out
}

/// A comma's offset and its opening bracket's.
type Comma = (usize, usize);

/// Every bracket pair in `text` (`()`, `[]`, `{}`, and `<>` where they
/// look like a generic's rather than a comparison or an arrow), and every
/// comma with the opening bracket it stands directly in. Strings and char
/// literals are skipped; a `'` after `&` or `<` is a lifetime.
fn brackets(text: &[char]) -> (Vec<(usize, usize)>, Vec<Comma>) {
    let at = |i: usize| text.get(i).copied().unwrap_or('\n');
    let mut stack: Vec<(char, usize)> = Vec::new();
    let mut pairs = Vec::new();
    let mut commas: Vec<Comma> = Vec::new();
    let mut quote: Option<char> = None;
    let mut i = 0;
    while i < text.len() {
        let c = text[i];
        if let Some(q) = quote {
            if c == '\\' {
                i += 2;
                continue;
            }
            // A string left open ends with its row (but a template's).
            if c == q || (c == '\n' && q != '`') {
                quote = None;
            }
            i += 1;
            continue;
        }
        match c {
            '"' | '`' => quote = Some(c),
            '\'' => {
                let prev = if i > 0 { at(i - 1) } else { ' ' };
                let ident = at(i + 1).is_alphabetic() || at(i + 1) == '_';
                let mut end = i + 1;
                while is_keyword(at(end)) {
                    end += 1;
                }
                let lifetime = ident
                    && at(end) != '\''
                    && (matches!(prev, '&' | '<') || stack.last().is_some_and(|&(o, _)| o == '<'));
                if !prev.is_alphanumeric() && !lifetime {
                    quote = Some('\'');
                }
            }
            '(' | '[' | '{' => stack.push((c, i)),
            '<' if !at(i + 1).is_whitespace()
                && !matches!(at(i + 1), '=' | '<')
                && at(i.wrapping_sub(1)) != '<' =>
            {
                stack.push(('<', i))
            }
            ')' | ']' | '}' => {
                let open = match c {
                    ')' => '(',
                    ']' => '[',
                    _ => '{',
                };
                // A `<` left open was a comparison: its commas are the
                // bracket's around it.
                while let Some(&('<', p)) = stack.last() {
                    stack.pop();
                    let owner = stack.last().map(|&(_, q)| q);
                    for comma in commas.iter_mut().rev() {
                        if comma.1 != p {
                            break;
                        }
                        comma.1 = owner.unwrap_or(usize::MAX);
                    }
                }
                if let Some(&(o, p)) = stack.last() {
                    if o == open {
                        stack.pop();
                        pairs.push((p, i));
                    }
                }
            }
            '>' if !matches!(at(i.wrapping_sub(1)), '-' | '=' | ' ' | '\t' | '\n')
                && at(i + 1) != '=' =>
            {
                if let Some(&('<', p)) = stack.last() {
                    stack.pop();
                    pairs.push((p, i));
                }
            }
            ',' => {
                if let Some(&(_, p)) = stack.last() {
                    commas.push((i, p));
                }
            }
            _ => {}
        }
        i += 1;
    }
    (pairs, commas)
}

/// The indent of `row` in columns, a tab a level of the document's width.
fn indent_of(b: &Buffer, row: usize) -> usize {
    let width = b.indent.width.max(1);
    b.line(row)
        .chars()
        .take_while(|c| is_blank_char(*c))
        .map(|c| if c == '\t' { width } else { 1 })
        .sum()
}

/// `ii`, `ai`, `aI` (vim-indent-object): the rows around `at` indented at
/// least as far as its own, blank rows inside them included; `above` adds
/// the row before them, `below` the row after (a block's opening and
/// closing rows). A blank row goes by the next row that is not.
fn indent(b: &Buffer, at: usize, above: bool, below: bool) -> Option<Span> {
    let last = last_row(b);
    let row = row_of(b, at).min(last);
    let base = (row..=last)
        .chain((0..row).rev())
        .find(|&r| !row_is_blank(b, r))?;
    let level = indent_of(b, base);
    let inside = |r: usize| row_is_blank(b, r) || indent_of(b, r) >= level;
    let (mut first, mut end) = (base, base);
    while first > 0 && inside(first - 1) {
        first -= 1;
    }
    while end < last && inside(end + 1) {
        end += 1;
    }
    while first < end && row_is_blank(b, first) {
        first += 1;
    }
    while end > first && row_is_blank(b, end) {
        end -= 1;
    }
    if above && first > 0 {
        let mut r = first - 1;
        while r > 0 && row_is_blank(b, r) {
            r -= 1;
        }
        first = r;
    }
    if below && end < last {
        let mut r = end + 1;
        while r < last && row_is_blank(b, r) {
            r += 1;
        }
        end = r;
    }
    Some(Span {
        range: line_start(b, first)..line_with_break(b, end).end,
        linewise: true,
    })
}

/// `ae`, `ie` (textobj-entire): every row, or for `ie` those between the
/// leading and trailing blank ones.
fn entire(b: &Buffer, inner: bool) -> Option<Span> {
    let (mut first, mut end) = (0, last_row(b));
    if inner {
        while first < end && row_is_blank(b, first) {
            first += 1;
        }
        while end > first && row_is_blank(b, end) {
            end -= 1;
        }
    }
    Some(Span {
        range: line_start(b, first)..line_with_break(b, end).end,
        linewise: true,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn obj(text: &str, at: usize, name: char, inner: bool) -> String {
        let b = Buffer::new(text);
        let span = object(&b, at, name, inner, 1).unwrap();
        b.slice(span.range)
    }

    #[test]
    fn words_and_quotes() {
        assert_eq!(obj("foo bar baz", 5, 'w', true), "bar");
        assert_eq!(obj("foo bar baz", 5, 'w', false), "bar ");
        assert_eq!(obj("foo bar", 5, 'w', false), " bar");
        assert_eq!(obj("foo bar", 3, 'w', true), " ");
        assert_eq!(obj("foo bar", 3, 'w', false), " bar");
        assert_eq!(obj("x = \"a b\" + 1", 6, '"', true), "a b");
        assert_eq!(obj("x = \"a b\" + 1", 0, '"', false), "\"a b\" ");
        assert_eq!(obj("x(\"a\")", 3, '"', true), "a");
    }

    #[test]
    fn brackets_and_tags() {
        assert_eq!(obj("f(a, (b))", 3, '(', true), "a, (b)");
        assert_eq!(obj("f(a, (b))", 6, 'b', false), "(b)");
        assert_eq!(obj("f(a, (b))", 1, ')', true), "a, (b)");
        let b = Buffer::new("fn f() {\n    a;\n    b;\n}\n");
        let span = object(&b, 15, '{', true, 1).unwrap();
        assert!(span.linewise);
        assert_eq!(b.slice(span.range), "    a;\n    b;\n");
        let b = Buffer::new("f(a, (b))");
        assert_eq!(
            b.slice(object(&b, 6, '(', true, 2).unwrap().range),
            "a, (b)"
        );
        assert_eq!(obj("<a><b>x</b> y</a>", 7, 't', true), "x");
        assert_eq!(
            obj("<a><b>x</b> y</a>", 12, 't', false),
            "<a><b>x</b> y</a>"
        );
    }

    #[test]
    fn arguments() {
        assert_eq!(obj("f(a, b, c)", 5, 'a', true), "b");
        assert_eq!(obj("f(a, b, c)", 5, 'a', false), "b, ");
        assert_eq!(obj("f(a, b, c)", 8, 'a', false), ", c");
        assert_eq!(obj("f(a)", 2, 'a', false), "a");
        assert_eq!(obj("f(a, g(b, c), d)", 5, 'a', true), "g(b, c)");
        assert_eq!(obj("f(a, g(b, c), d)", 10, 'a', true), "c");
        assert_eq!(obj("f(\"a, b\", c)", 3, 'a', true), "\"a, b\"");
        assert_eq!(obj("f('a, b', c)", 3, 'a', true), "'a, b'");
        assert_eq!(obj("Map<K, V>", 7, 'a', true), "V");
        assert_eq!(
            obj("fn f<'a, T>(x: &'a T, y: u8)", 13, 'a', true),
            "x: &'a T"
        );
        assert_eq!(obj("f(a -> b, c)", 3, 'a', true), "a -> b");
        assert_eq!(obj("f(a < b, c)", 3, 'a', true), "a < b");
        assert_eq!(obj("[1,\n  2,\n  3]", 6, 'a', false), "2,\n  ");
    }

    #[test]
    fn indents_and_entire() {
        let t = "fn f() {\n    a;\n\n    if x {\n        b;\n    }\n}\n";
        assert_eq!(
            obj(t, 14, 'i', true),
            "    a;\n\n    if x {\n        b;\n    }\n"
        );
        assert_eq!(obj(t, 38, 'i', true), "        b;\n");
        assert_eq!(obj(t, 38, 'i', false), "    if x {\n        b;\n");
        assert_eq!(obj(t, 38, 'I', false), "    if x {\n        b;\n    }\n");
        assert_eq!(obj(t, 38, 'I', true), "        b;\n");
        assert_eq!(obj("\n\na\nb\n\n", 3, 'e', true), "a\nb\n");
        assert_eq!(obj("\n\na\nb\n\n", 3, 'e', false), "\n\na\nb\n\n");
    }

    #[test]
    fn paragraphs() {
        let t = "a\nb\n\n\nc\n";
        assert_eq!(obj(t, 0, 'p', true), "a\nb\n");
        assert_eq!(obj(t, 0, 'p', false), "a\nb\n\n\n");
        assert_eq!(obj(t, 6, 'p', false), "\n\nc\n");
        assert_eq!(obj(t, 4, 'p', true), "\n\n");
    }
}
