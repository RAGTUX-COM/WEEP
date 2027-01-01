//! The word-level highlights inside a changed block of the Changed Files
//! tab (M10 diff forms; `diff.*.word` in Fleet's theme). Fleet's card shows
//! `let v3 = 3;` against `let v3 = 333; // changed` with `3;` and
//! `333; // changed` highlighted (the git probe's hunk-01): the words are
//! matched first, then the punctuation next to a matched word (or a text's
//! end) on either side of each gap; what is left between is one fragment.
//! The rule is read off that one shot and IntelliJ's by-word comparison it
//! resembles: an estimate past it.

use crate::{diff_lines, LineOp};
use std::ops::Range;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Kind {
    /// A run of letters, digits and `_`.
    Word,
    /// Any other char, one token each.
    Punct,
}

#[derive(Clone, Debug)]
struct Token {
    range: Range<usize>,
    kind: Kind,
}

fn kind_of(c: char) -> Kind {
    if c.is_alphanumeric() || c == '_' {
        Kind::Word
    } else {
        Kind::Punct
    }
}

fn tokens(text: &str) -> Vec<Token> {
    let mut out: Vec<Token> = Vec::new();
    for (i, c) in text.char_indices() {
        if c.is_whitespace() {
            continue;
        }
        let kind = kind_of(c);
        let end = i + c.len_utf8();
        match out.last_mut() {
            Some(last) if last.kind == kind && kind == Kind::Word && last.range.end == i => {
                last.range.end = end
            }
            _ => out.push(Token {
                range: i..end,
                kind,
            }),
        }
    }
    out
}

/// One changed piece of a block: byte ranges in the old and the new text;
/// an empty range is where the other side's piece would go.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WordChange {
    pub old: Range<usize>,
    pub new: Range<usize>,
}

/// The changed pieces of two texts (a change's old lines and its new ones,
/// joined with `\n`), in order.
pub fn word_diff(old: &str, new: &str) -> Vec<WordChange> {
    let trim = |text: &str, r: Range<usize>| {
        let part = &text[r.clone()];
        let body = part.trim();
        let start = if body.is_empty() {
            r.start
        } else {
            r.end - part.trim_start().len()
        };
        start..start + body.len()
    };
    gaps(old, new, |a, b| WordChange {
        old: trim(old, a),
        new: trim(new, b),
    })
}

/// Retain changed whitespace, including a zero-width insertion point on
/// the opposite side. Equal trailing space stays with the following word.
pub fn inline_diff(old: &str, new: &str) -> Vec<WordChange> {
    gaps(old, new, |mut a, mut b| {
        for (x, y) in old[a.clone()]
            .chars()
            .rev()
            .zip(new[b.clone()].chars().rev())
        {
            if x != y || !x.is_whitespace() {
                break;
            }
            a.end -= x.len_utf8();
            b.end -= y.len_utf8();
        }
        for (x, y) in old[a.clone()].chars().zip(new[b.clone()].chars()) {
            if x != y || !x.is_whitespace() {
                break;
            }
            a.start += x.len_utf8();
            b.start += y.len_utf8();
        }
        WordChange { old: a, new: b }
    })
}

fn gaps(
    old: &str,
    new: &str,
    fragment: impl Fn(Range<usize>, Range<usize>) -> WordChange,
) -> Vec<WordChange> {
    let (a, b) = (tokens(old), tokens(new));
    fn words<'a>(text: &'a str, tokens: &[Token]) -> (Vec<usize>, Vec<&'a str>) {
        tokens
            .iter()
            .enumerate()
            .filter(|(_, token)| token.kind == Kind::Word)
            .map(|(i, token)| (i, &text[token.range.clone()]))
            .unzip()
    }
    let (a_ix, a_words) = words(old, &a);
    let (b_ix, b_words) = words(new, &b);
    let anchors = diff_lines(&a_words, &b_words)
        .into_iter()
        .filter_map(|op| match op {
            LineOp::Keep(i, j) => Some((a_ix[i], b_ix[j])),
            _ => None,
        });
    let mut out = Vec::new();
    let (mut x, mut y) = (0, 0);
    let mut keep = |i: usize, j: usize| {
        let p = a.get(i).map_or(old.len()..old.len(), |t| t.range.clone());
        let q = b.get(j).map_or(new.len()..new.len(), |t| t.range.clone());
        if p.start > x || q.start > y {
            let change = fragment(x..p.start, y..q.start);
            if !change.old.is_empty() || !change.new.is_empty() {
                out.push(change);
            }
        }
        (x, y) = (p.end, q.end);
    };

    let (mut start_a, mut start_b) = (0, 0);
    for (i, j) in anchors.chain([(a.len(), b.len())]) {
        let same = |l: usize, r: usize| {
            a[l].kind == Kind::Punct
                && b[r].kind == Kind::Punct
                && old[a[l].range.clone()] == new[b[r].range.clone()]
        };
        while start_a < i && start_b < j && same(start_a, start_b) {
            keep(start_a, start_b);
            start_a += 1;
            start_b += 1;
        }
        let mut suffix = 0;
        while suffix < i - start_a && suffix < j - start_b && same(i - 1 - suffix, j - 1 - suffix) {
            suffix += 1;
        }
        for k in (0..=suffix).rev() {
            keep(i - k, j - k);
        }
        (start_a, start_b) = (i + 1, j + 1);
    }
    out
}

/// The parts of byte `ranges` of `text` on each of its lines (split at
/// `\n`), relative to the line's start, without the whitespace at their
/// ends; a line no range touches gets none.
pub fn line_pieces(text: &str, ranges: &[Range<usize>]) -> Vec<Vec<Range<usize>>> {
    line_pieces_by(text, ranges, |r| r, |_, part| part)
}

/// Split one side of a diff without losing which change owns each piece.
/// Word changes are ordered and disjoint, so a line only visits its own
/// changes and the first one beyond it. Other callers may supply ranges
/// in arbitrary order, in which case output still follows their order.
pub fn line_pieces_by<T, U>(
    text: &str,
    changes: &[T],
    range: impl Fn(&T) -> &Range<usize>,
    piece: impl Fn(&T, Range<usize>) -> U,
) -> Vec<Vec<U>> {
    line_segments(text, changes, range, |change, line, r| {
        let part = &line[r.clone()];
        let body = part.trim();
        if body.is_empty() {
            return None;
        }
        let start = r.end - part.trim_start().len();
        Some(piece(change, start..start + body.len()))
    })
}

/// Includes changed spaces and the insertion point on the shorter side.
pub fn line_segments<T, U>(
    text: &str,
    mut changes: &[T],
    range: impl Fn(&T) -> &Range<usize>,
    piece: impl Fn(&T, &str, Range<usize>) -> Option<U>,
) -> Vec<Vec<U>> {
    let ordered = changes
        .windows(2)
        .all(|pair| range(&pair[0]).start <= range(&pair[1]).start);
    let mut out = Vec::new();
    let mut start = 0;
    for line in text.split('\n') {
        let end = start + line.len();
        let mut pieces = Vec::new();
        while changes.first().is_some_and(|c| range(c).end < start) {
            changes = &changes[1..];
        }
        for change in changes {
            let r = range(change);
            if ordered && r.start > end {
                break;
            }
            let (s, e) = (r.start.max(start), r.end.min(end));
            if s < e || (s == e && (r.is_empty() || r.end > end)) {
                pieces.extend(piece(change, line, s - start..e - start));
            }
        }
        out.push(pieces);
        start = end + 1;
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn inline_ranges_rebuild_the_new_text_in_order() {
        let cases = [
            "",
            " ",
            "\n",
            "a\tb",
            "a. (#a)",
            "y\na\nb",
            " a b  ",
            "файл\t🙂!",
            "ё .()",
        ];
        for a in cases {
            for b in cases {
                let changes = inline_diff(a, b);
                assert_eq!(changes.is_empty(), a == b);
                let mut copy = a.to_owned();
                for c in changes.iter().rev() {
                    copy.replace_range(c.old.clone(), &b[c.new.clone()]);
                }
                assert_eq!(copy, b, "{a:?} -> {b:?}");
            }
        }
    }

    #[test]
    fn touching_words_separated_by_whitespace_are_distinct() {
        let change = inline_diff("a = b", "a=b");
        assert_eq!(
            change,
            [
                WordChange {
                    old: 1..2,
                    new: 1..1
                },
                WordChange {
                    old: 3..4,
                    new: 2..2
                }
            ]
        );
        assert_eq!(pieces("a a", "a b"), vec![pair("a", "b")]);
        assert!(word_diff("a = b", "a=b").is_empty());
    }

    fn pieces(old: &str, new: &str) -> Vec<(String, String)> {
        word_diff(old, new)
            .into_iter()
            .map(|c| (old[c.old].to_string(), new[c.new].to_string()))
            .collect()
    }

    fn pair(a: &str, b: &str) -> (String, String) {
        (a.to_string(), b.to_string())
    }

    /// Fleet's shot (hunk-01): the changed number and what follows it up to
    /// the line's end, the `;` included, as one piece on each side.
    #[test]
    fn highlights_as_fleets_shot_does() {
        assert_eq!(
            pieces("    let v3 = 3;", "    let v3 = 333; // changed"),
            vec![pair("3;", "333; // changed")]
        );
    }

    #[test]
    fn punctuation_beside_a_matched_word_or_an_end_is_kept() {
        assert_eq!(pieces("x = 3;", "x = 4;"), vec![pair("3", "4")]);
        assert_eq!(
            pieces("foo(a, b)", "bar(a, c)"),
            vec![pair("foo", "bar"), pair("b", "c")]
        );
    }

    #[test]
    fn an_insertion_is_empty_on_the_old_side() {
        let changes = word_diff("let a = 1;", "let mut a = 1;");
        assert_eq!(changes.len(), 1);
        assert!(changes[0].old.is_empty());
        assert_eq!(&"let mut a = 1;"[changes[0].new.clone()], "mut");
        // After `let` and its space: where `mut` would go.
        assert_eq!(changes[0].old.start, 3);
    }

    #[test]
    fn equal_texts_and_whitespace_alone_have_no_pieces() {
        assert!(word_diff("a b", "a b").is_empty());
        assert!(word_diff("a  b", "a b").is_empty());
        assert!(word_diff("", "").is_empty());
    }

    #[test]
    fn nothing_in_common_is_one_piece() {
        assert_eq!(
            pieces("alpha", "beta gamma"),
            vec![pair("alpha", "beta gamma")]
        );
        let changes = word_diff("", "new");
        assert_eq!(
            changes,
            vec![WordChange {
                old: 0..0,
                new: 0..3
            }]
        );
    }

    #[test]
    fn pieces_split_at_lines_without_their_indentation() {
        let text = "a = 1;\n    b = 2;";
        // One range from `1` through `2`.
        let r = 4..text.len() - 1;
        assert_eq!(line_pieces(text, &[r]), vec![vec![4..6], vec![4..9]]);
        assert_eq!(line_pieces("x\ny", &[]), vec![vec![], vec![]]);
    }

    #[test]
    fn pieces_keep_their_change_across_crlf_and_blank_lines() {
        let text = "π; кот\r\n \n\u{2003}猫! \n";
        let cat = text.find('猫').unwrap();
        let ranges = [
            (0..2, 'a'),
            (2..2, 'b'),
            (3..cat + 3, 'c'),
            (cat + 3..text.len(), 'd'),
        ];
        let rows = line_pieces_by(text, &ranges, |c| &c.0, |c, part| (part, c.1));
        assert_eq!(
            rows,
            vec![
                vec![(0..2, 'a'), (4..10, 'c')],
                vec![],
                vec![(3..6, 'c'), (6..7, 'd')],
                vec![],
            ]
        );
        assert_eq!(
            line_pieces("a b\nc", &[2..5, 0..3]),
            vec![vec![2..3, 0..3], vec![0..1]]
        );
    }

    #[test]
    fn a_block_of_lines_is_compared_as_one() {
        let old = "fn f() {\n    one();\n}";
        let new = "fn f() {\n    two();\n}";
        assert_eq!(pieces(old, new), vec![pair("one", "two")]);
    }
}
