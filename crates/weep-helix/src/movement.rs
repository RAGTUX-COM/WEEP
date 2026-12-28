//! Helix's motions as plain functions of a buffer and a range: the word
//! motions (which select the word they pass, with the blanks after it),
//! the finds that cross lines, the paragraphs.

use crate::text::{ch, line_start, next, prev, row_of, Range};
use weep_text::Buffer;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Word {
    NextStart,
    NextEnd,
    PrevStart,
    PrevEnd,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Class {
    Eol,
    Blank,
    Word,
    Punctuation,
}

fn class(c: char) -> Class {
    if c == '\n' {
        Class::Eol
    } else if c.is_whitespace() {
        Class::Blank
    } else if c.is_alphanumeric() || c == '_' {
        Class::Word
    } else {
        Class::Punctuation
    }
}

/// Whether a word ends between `a` and `b`; a WORD (`long`) only ends at
/// blanks and line breaks.
fn boundary(a: char, b: char, long: bool) -> bool {
    let (x, y) = (class(a), class(b));
    if long
        && matches!(
            (x, y),
            (Class::Word, Class::Punctuation) | (Class::Punctuation, Class::Word)
        )
    {
        return false;
    }
    x != y
}

/// Whether the motion stops between `prev` and `next`, the chars in the
/// order the motion passes them.
fn stops(target: Word, prev: char, next: char, long: bool) -> bool {
    if !boundary(prev, next, long) {
        return false;
    }
    match target {
        Word::NextStart | Word::PrevEnd => next == '\n' || !next.is_whitespace(),
        Word::NextEnd | Word::PrevStart => !prev.is_whitespace() || next == '\n',
    }
}

/// One step of a word motion from `origin`, whose head is where the scan
/// starts: the anchor moves up to where the word begins.
fn step(b: &Buffer, target: Word, long: bool, origin: Range) -> Range {
    let back = matches!(target, Word::PrevStart | Word::PrevEnd);
    let peek = |head: usize| {
        if back {
            head.checked_sub(1).and_then(|p| ch(b, p))
        } else {
            ch(b, head)
        }
    };
    let advance = |head: &mut usize| {
        if back {
            *head -= 1
        } else {
            *head += 1
        }
    };
    let mut anchor = origin.anchor;
    let mut head = origin.head;
    let mut prev = if back {
        ch(b, head)
    } else {
        head.checked_sub(1).and_then(|p| ch(b, p))
    };
    // Line breaks at the start are passed over.
    while peek(head) == Some('\n') {
        prev = Some('\n');
        advance(&mut head);
    }
    if prev == Some('\n') {
        anchor = head;
    }
    let start = head;
    while let Some(next) = peek(head) {
        if prev.is_none_or(|p| stops(target, p, next, long)) {
            if head == start {
                anchor = head;
            } else {
                break;
            }
        }
        prev = Some(next);
        advance(&mut head);
    }
    Range::new(anchor, head)
}

/// `w`, `e`, `b` and their WORD forms, `count` times: the range of the
/// last word passed.
pub fn word_move(b: &Buffer, range: Range, count: usize, target: Word, long: bool) -> Range {
    let back = matches!(target, Word::PrevStart | Word::PrevEnd);
    let len = b.len_chars();
    if (back && range.head == 0) || (!back && range.head == len) {
        return range;
    }
    // The scan starts from the block cursor's char.
    let mut at = if back {
        if range.anchor < range.head {
            Range::new(range.head, prev(b, range.head))
        } else {
            Range::new(next(b, range.head), range.head)
        }
    } else if range.anchor < range.head {
        Range::new(prev(b, range.head), range.head)
    } else {
        Range::new(range.head, next(b, range.head))
    };
    for _ in 0..count.max(1) {
        let next = step(b, target, long, at);
        if next == at {
            break;
        }
        at = next;
    }
    at
}

/// The `count`th `c` after `pos` (before it, backward), anywhere in the
/// text; `till` stops a char short and passes over a `c` right beside
/// `pos`, so a repeat moves on.
pub fn find_char(
    b: &Buffer,
    pos: usize,
    c: char,
    forward: bool,
    till: bool,
    count: usize,
) -> Option<usize> {
    let len = b.len_chars();
    let mut n = count.max(1);
    if forward {
        let from = next(b, pos);
        if till && ch(b, from) == Some(c) {
            n += 1;
        }
        let mut p = from;
        while p < len {
            if ch(b, p) == Some(c) {
                n -= 1;
                if n == 0 {
                    return Some(if till { p.saturating_sub(1) } else { p });
                }
            }
            p += 1;
        }
        None
    } else {
        if till && pos > 0 && ch(b, pos - 1) == Some(c) {
            n += 1;
        }
        let mut p = pos;
        while p > 0 {
            p -= 1;
            if ch(b, p) == Some(c) {
                n -= 1;
                if n == 0 {
                    return Some(if till { next(b, p) } else { p });
                }
            }
        }
        None
    }
}

fn row_empty(b: &Buffer, row: usize) -> bool {
    b.line_len(row) == 0
}

/// `]p`: from the cursor to the start of the `count`th paragraph after it.
pub fn next_paragraph(b: &Buffer, range: Range, count: usize, extend: bool) -> Range {
    let rows = b.line_count();
    let cursor = range.cursor(b);
    let mut row = row_of(b, cursor);
    let at_end = cursor >= line_start(b, row) + b.line_len(row);
    let hop = row_empty(b, row) && row + 1 < rows && !row_empty(b, row + 1) && at_end;
    if hop {
        row += 1;
    }
    for _ in 0..count.max(1) {
        while row < rows && !row_empty(b, row) {
            row += 1;
        }
        while row < rows && row_empty(b, row) {
            row += 1;
        }
        if row >= rows {
            break;
        }
    }
    let head = if row >= rows {
        b.len_chars()
    } else {
        line_start(b, row)
    };
    if extend {
        let r = range.put_cursor(b, head, true);
        Range::new(r.anchor, head)
    } else {
        Range::new(if hop { range.head } else { cursor }, head)
    }
}

/// `[p`: from the cursor back to the start of the paragraph it is in (the
/// one before, from a paragraph's first char).
pub fn prev_paragraph(b: &Buffer, range: Range, count: usize, extend: bool) -> Range {
    let cursor = range.cursor(b);
    let mut row = row_of(b, cursor);
    let first = cursor == line_start(b, row);
    let hop = row > 0 && row_empty(b, row - 1) && !row_empty(b, row) && first;
    if hop {
        row -= 1;
    }
    for _ in 0..count.max(1) {
        while row > 0 && row_empty(b, row) {
            row -= 1;
        }
        while row > 0 && !row_empty(b, row - 1) {
            row -= 1;
        }
        if row == 0 {
            break;
        }
    }
    let head = line_start(b, row);
    if extend {
        let r = range.put_cursor(b, head, true);
        Range::new(r.anchor, head)
    } else {
        let anchor = if hop { cursor } else { next(b, cursor) };
        Range::new(anchor, head)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn w(text: &str, at: (usize, usize), target: Word, count: usize) -> (usize, usize) {
        let b = Buffer::new(text);
        let r = word_move(&b, Range::new(at.0, at.1), count, target, false);
        (r.anchor, r.head)
    }

    #[test]
    fn a_word_motion_selects_the_word_it_passes() {
        // `w` takes the word with the blanks after it.
        assert_eq!(w("one two three\n", (0, 1), Word::NextStart, 1), (0, 4));
        assert_eq!(w("one two three\n", (0, 4), Word::NextStart, 1), (4, 8));
        assert_eq!(w("one two three\n", (0, 1), Word::NextStart, 2), (4, 8));
        // `e` stops on the word's last char.
        assert_eq!(w("one two three\n", (0, 1), Word::NextEnd, 1), (0, 3));
        assert_eq!(w("one two three\n", (0, 3), Word::NextEnd, 1), (3, 7));
        // `b` goes back to the word's start.
        assert_eq!(w("one two three\n", (5, 6), Word::PrevStart, 1), (6, 4));
        assert_eq!(w("one two three\n", (6, 4), Word::PrevStart, 1), (4, 0));
        // Punctuation is a word of its own; a line break is passed over.
        assert_eq!(w("a.b\nc\n", (0, 1), Word::NextStart, 1), (1, 2));
        assert_eq!(w("ab\ncd\n", (0, 2), Word::NextStart, 1), (3, 5));
    }

    #[test]
    fn finds_cross_lines() {
        let b = Buffer::new("ab\ncxd\nx\n");
        assert_eq!(find_char(&b, 0, 'x', true, false, 1), Some(4));
        assert_eq!(find_char(&b, 0, 'x', true, true, 1), Some(3));
        assert_eq!(find_char(&b, 3, 'x', true, true, 1), Some(6));
        assert_eq!(find_char(&b, 7, 'x', false, false, 1), Some(4));
        assert_eq!(find_char(&b, 7, 'x', false, true, 1), Some(5));
        assert_eq!(find_char(&b, 0, 'q', true, false, 1), None);
    }
}
